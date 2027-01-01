//! Libraries open once per process, and a host's generation of them is published whole.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{Generations, Refusal};
use crate::Config;
use crate::control::providers::loaded;

/// The modules of the JavaScript SDK a package that adds Store types imports.
const SDK: [&str; 9] = [
    "store.js",
    "profile.js",
    "kinds.js",
    "model.js",
    "slots.js",
    "reach.js",
    "errors.js",
    "timers.js",
    "wait.js",
];

fn folder(name: &str) -> PathBuf {
    static NEXT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
    let dir = crate::test_isolation::temp_dir().join(format!(
        "canoa-generation-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

/// A package of scripts in `root/NAME` that adds the Store type `type_id`: a manifest, the SDK modules it imports and one module.
fn package(root: &Path, name: &str, type_id: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("sdk")).expect("a folder");
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/js/canoa-sdk/src");
    for file in SDK {
        std::fs::copy(sdk.join(file), dir.join("sdk").join(file)).expect("an SDK module");
    }
    std::fs::write(
        dir.join(format!("{name}.js")),
        format!(
            "import {{ StoreExtension }} from './sdk/store.js';\n\
             export class Notes extends StoreExtension {{\n  static title = 'Notes';\n  static publisher = 'Example';\n  \
             static types = [{{ id: '{type_id}', title: 'Notes', icon: 'extension' }}];\n}}\n"
        ),
    )
    .expect("the module");
    std::fs::write(
        dir.join(format!("{name}.guatiao")),
        format!(
            "type = \"js\"\nname = \"{name}\"\nkinds = [\"store_extension\"]\npaths = [\".\"]\n"
        ),
    )
    .expect("the manifest");
    std::fs::write(
        dir.join("package.json"),
        format!(
            "{{\"name\": \"{name}\", \"version\": \"1.0.0\", \"type\": \"module\", \"exports\": \"./{name}.js\"}}\n"
        ),
    )
    .expect("the package");
    dir
}

/// A canoa.cfg that loads each of `packages` (name and folder) as an extension.
fn config_of(root: &Path, packages: &[(&str, &Path)]) -> Config {
    let mut text = String::new();
    for (name, dir) in packages {
        let dirs = serde_json::to_string(&dir.display().to_string()).expect("text");
        text.push_str(&format!(
            "[host.extensions.{name}]\nsource = \"bundled:js\"\nsource_settings = {{ dirs = [{dirs}] }}\nprovider = \"{name}_notes\"\n"
        ));
    }
    Config::from_str_in(&text, root).expect("canoa.cfg parses")
}

fn registry_of(config: &Config, name: &str) -> Arc<coqui_acp_api::guatiao::library::Registry> {
    loaded(config)
        .iter()
        .find(|(each, _)| each == name)
        .map(|(_, registry)| Arc::clone(registry))
        .unwrap_or_else(|| panic!("{name} is loaded"))
}

#[test]
fn a_library_is_opened_once_whichever_reading_of_canoa_cfg_asks_for_it() {
    let root = folder("once");
    let notes = package(&root, "notes_once", "once_type");
    // Two readings of the same file are two configurations, each with a cache of its own.
    let first = config_of(&root, &[("notes_once", &notes)]);
    let second = config_of(&root, &[("notes_once", &notes)]);
    let one = registry_of(&first, "notes_once");
    let other = registry_of(&second, "notes_once");
    assert!(
        Arc::ptr_eq(&one, &other),
        "the second reader opened the library again"
    );
    drop((first, second));
    // A third reading, after the first two are gone, still finds the library open.
    let third = config_of(&root, &[("notes_once", &notes)]);
    assert!(Arc::ptr_eq(&one, &registry_of(&third, "notes_once")));
}

#[test]
fn the_registry_a_library_was_first_opened_in_outlives_the_configuration_that_asked_for_it() {
    let root = folder("outlives");
    let notes = package(&root, "notes_outlives", "outlives_type");
    let first = {
        let config = config_of(&root, &[("notes_outlives", &notes)]);
        Arc::downgrade(&registry_of(&config, "notes_outlives"))
    };
    // A native library keeps the host of the registry that loaded it first, which answers its lookups only while that registry
    // lives: nothing but the process may end it.
    assert!(
        first.upgrade().is_some(),
        "the registry that first opened the library was dropped with its configuration"
    );
}

#[test]
fn a_library_whose_files_changed_is_another_library() {
    let root = folder("changed");
    let notes = package(&root, "notes_changed", "changed_type");
    let before = registry_of(
        &config_of(&root, &[("notes_changed", &notes)]),
        "notes_changed",
    );
    let module = notes.join("notes_changed.js");
    let mut text = std::fs::read_to_string(&module).expect("the module");
    text.push_str("// changed\n");
    std::fs::write(&module, text).expect("changed");
    let after = registry_of(
        &config_of(&root, &[("notes_changed", &notes)]),
        "notes_changed",
    );
    assert!(
        !Arc::ptr_eq(&before, &after),
        "a changed script was served from the copy opened before it changed"
    );
}

#[test]
fn a_generation_a_reader_holds_never_gains_what_a_later_one_adds() {
    let root = folder("reader");
    let notes = package(&root, "notes_reader", "reader_type");
    let generations = Generations::new(&config_of(&root, &[]));
    let held = generations.current();
    assert_eq!(held.epoch(), 1);
    assert!(!held.holds("notes_reader"));

    let published = generations
        .extend(&config_of(&root, &[("notes_reader", &notes)]))
        .expect("added");
    assert_eq!(published.epoch, 2);
    assert_eq!(published.added, ["notes_reader"]);
    assert!(published.removed.is_empty());
    assert!(
        !held.holds("notes_reader"),
        "the generation a reader holds changed under it"
    );
    assert_eq!(held.epoch(), 1);
    let now = generations.current();
    assert_eq!(now.epoch(), 2);
    assert!(now.holds("notes_reader"));
}

#[test]
fn readers_on_other_threads_see_a_whole_generation_while_one_is_published() {
    let root = folder("threads");
    let notes = package(&root, "notes_threads", "threads_type");
    let generations = Generations::new(&config_of(&root, &[]));
    let with = config_of(&root, &[("notes_threads", &notes)]);
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let generations = Arc::clone(&generations);
            std::thread::spawn(move || {
                for _ in 0..2000 {
                    let seen = generations.current();
                    // A generation is its epoch and its libraries together: never one without the other.
                    assert_eq!(
                        seen.holds("notes_threads"),
                        seen.epoch() >= 2,
                        "epoch {} with{} the library",
                        seen.epoch(),
                        if seen.holds("notes_threads") {
                            ""
                        } else {
                            "out"
                        }
                    );
                }
            })
        })
        .collect();
    generations.extend(&with).expect("added");
    for reader in readers {
        reader.join().expect("a reader finished");
    }
}

#[test]
fn a_library_that_offers_what_another_serves_is_refused_and_publishes_nothing() {
    let root = folder("collision");
    let first = package(&root, "notes_first", "same_type");
    let second = package(&root, "notes_second", "same_type");
    let generations = Generations::new(&config_of(&root, &[("notes_first", &first)]));
    assert!(generations.current().holds("notes_first"));
    let refused = generations
        .extend(&config_of(
            &root,
            &[("notes_first", &first), ("notes_second", &second)],
        ))
        .expect_err("the Store type is taken");
    let Refusal(why) = refused;
    assert!(
        why.contains("notes_second") && why.contains("same_type"),
        "the refusal says which and why: {why}"
    );
    let now = generations.current();
    assert_eq!(now.epoch(), 1, "a refusal publishes nothing");
    assert!(!now.holds("notes_second"));
}

#[test]
fn a_configuration_that_changes_nothing_publishes_nothing() {
    let root = folder("same");
    let notes = package(&root, "notes_same", "same_only_type");
    let generations = Generations::new(&config_of(&root, &[("notes_same", &notes)]));
    let published = generations
        .extend(&config_of(&root, &[("notes_same", &notes)]))
        .expect("nothing to add");
    assert!(!published.changed());
    assert_eq!(published.epoch, 1);
    assert_eq!(generations.current().epoch(), 1);
}

#[test]
fn a_removed_library_leaves_the_next_generation_and_the_one_a_reader_holds_keeps_it() {
    let root = folder("removed");
    let notes = package(&root, "notes_removed", "removed_type");
    let generations = Generations::new(&config_of(&root, &[("notes_removed", &notes)]));
    let held = generations.current();
    let published = generations.extend(&config_of(&root, &[])).expect("removed");
    assert_eq!(published.removed, ["notes_removed"]);
    assert!(held.holds("notes_removed"));
    assert!(!generations.current().holds("notes_removed"));
}

/// The Store type ids the registry's extensions offer, as the host reads them.
fn type_ids(registry: &coqui_acp_api::guatiao::library::Registry) -> Vec<String> {
    let mut ids = Vec::new();
    for offer in registry.offers::<dyn canoa::store::extension::StoreExtension>() {
        if let Some(info) = offer
            .default_instance()
            .and_then(|extension| extension.describe().ok())
        {
            ids.extend(info.types.into_iter().map(|kind| kind.id));
        }
    }
    ids
}

#[test]
fn a_script_package_that_changed_is_loaded_apart_and_the_old_build_stops_answering_other_libraries()
{
    let root = folder("reload");
    let other = package(&root, "notes_other", "reload_other_type");
    let swapped = package(&root, "notes_swapped", "reload_one");
    let both = || {
        config_of(
            &root,
            &[("notes_other", &other), ("notes_swapped", &swapped)],
        )
    };
    let generations = Generations::new(&both());
    let held = generations.current();
    let old = registry_of(&both(), "notes_swapped");
    let neighbour = registry_of(&both(), "notes_other");
    // A call that began on the old build: an instance of its provider, kept across the reload.
    let in_flight = old
        .offers::<dyn canoa::store::extension::StoreExtension>()
        .next()
        .expect("the old build's provider");

    // The same name, a folder whose files changed.
    package(&root, "notes_swapped", "reload_two_longer");
    let published = generations.extend(&both()).expect("reloaded");
    assert_eq!(published.epoch, 2);
    assert_eq!(published.added, ["notes_swapped"]);
    assert_eq!(published.removed, ["notes_swapped"]);

    let now = generations.current();
    let new = now
        .plain()
        .into_iter()
        .find(|registry| type_ids(registry).contains(&"reload_two_longer".to_owned()))
        .expect("the next generation lists the new build");
    assert!(
        !Arc::ptr_eq(&new, &old),
        "the new build is a registry of its own"
    );
    assert_eq!(type_ids(&new), ["reload_two_longer"]);
    // The call in flight finishes on the code it started on, and so does a reader of the generation before.
    let info = in_flight
        .default_instance()
        .expect("an instance")
        .describe()
        .expect("the old build still answers");
    assert_eq!(
        info.types
            .iter()
            .map(|kind| kind.id.as_str())
            .collect::<Vec<_>>(),
        ["reload_one"]
    );
    assert_eq!(held.epoch(), 1);
    assert!(
        held.plain()
            .iter()
            .any(|registry| Arc::ptr_eq(registry, &old)),
        "the generation a reader holds keeps the old build"
    );
    assert!(
        !now.plain()
            .iter()
            .any(|registry| Arc::ptr_eq(registry, &old)),
        "the next generation lists the old build no more"
    );
    // A script that asks its host for a provider reaches the libraries the registry answers for as peers: the old build is no
    // longer one of them, whichever library asks, and the new build is.
    assert!(
        !neighbour.remove_peer(&old),
        "a library still finds providers of the build that was replaced"
    );
    assert!(
        !new.remove_peer(&old),
        "the new build still finds providers of the build that was replaced"
    );
    assert!(
        neighbour.remove_peer(&new),
        "a library finds the providers of the new build"
    );
}

#[test]
fn a_reload_that_offers_what_another_library_serves_is_refused_and_the_old_build_stays() {
    let root = folder("reload_refused");
    let other = package(&root, "notes_neighbour", "refused_other_type");
    let swapped = package(&root, "notes_kept", "refused_one");
    let config = || {
        config_of(
            &root,
            &[("notes_neighbour", &other), ("notes_kept", &swapped)],
        )
    };
    let generations = Generations::new(&config());
    let old = registry_of(&config(), "notes_kept");
    let neighbour = registry_of(&config(), "notes_neighbour");
    // The new files offer the Store type the neighbour serves.
    package(&root, "notes_kept", "refused_other_type");
    let reading = config();
    let Refusal(why) = generations
        .extend(&reading)
        .expect_err("the Store type is taken");
    assert!(
        why.contains("notes_kept") && why.contains("refused_other_type"),
        "{why}"
    );
    let now = generations.current();
    assert_eq!(now.epoch(), 1, "a refusal publishes nothing");
    assert!(
        now.plain()
            .iter()
            .any(|registry| Arc::ptr_eq(registry, &old)),
        "the old build is still the one served"
    );
    assert!(
        neighbour.remove_peer(&old),
        "a refused reload left the old build's peering alone"
    );
    // What was opened for the refused reading is served by no one, so no library finds its providers.
    let unpublished = registry_of(&reading, "notes_kept");
    assert!(!Arc::ptr_eq(&unpublished, &old));
    assert!(
        !neighbour.remove_peer(&unpublished),
        "a library finds providers of a build that was refused"
    );
}

/// The native sample extension the examples build, when this build has made it.
fn native_sample() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let examples = exe
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())?
        .join("examples");
    let name = format!(
        "{}sample_extension{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let file = examples.join(name);
    file.is_file().then_some(file)
}

#[test]
fn a_native_library_stays_in_the_registry_that_first_loaded_it_through_every_generation() {
    let Some(library) = native_sample() else {
        panic!("build the examples first: cargo build -p canoa-host --examples");
    };
    let root = folder("native");
    let text = format!(
        "[host.extensions.sample]\nlibrary = {}\nprovider = \"sample_extension\"\n",
        serde_json::to_string(&library.display().to_string()).expect("text")
    );
    let with = Config::from_str_in(&text, &root).expect("parses");
    let generations = Generations::new(&config_of(&root, &[]));
    generations.extend(&with).expect("added");
    let first = generations.current();
    let loaded_first = first
        .libraries()
        .iter()
        .find(|(name, _)| name == "sample")
        .map(|(_, registry)| Arc::downgrade(registry))
        .expect("the library is in the generation");
    // A later generation without it, then one with it again, from readings of canoa.cfg of their own.
    generations.extend(&config_of(&root, &[])).expect("removed");
    drop(first);
    let again = Config::from_str_in(&text, &root).expect("parses");
    generations.extend(&again).expect("added again");
    let now = generations.current();
    let reused = now
        .libraries()
        .iter()
        .find(|(name, _)| name == "sample")
        .map(|(_, registry)| Arc::clone(registry))
        .expect("the library is back");
    // Its file is mapped once, with the host of the registry that loaded it first: that registry serves every later generation.
    assert!(
        std::ptr::eq(
            Arc::as_ptr(&reused),
            loaded_first
                .upgrade()
                .map_or(core::ptr::null(), |r| Arc::as_ptr(&r))
        ),
        "a later generation loaded the file into a registry of its own"
    );
}

#[test]
fn a_library_that_does_not_open_is_tried_again_the_next_time() {
    let Some(sample) = native_sample() else {
        panic!("build the examples first: cargo build -p canoa-host --examples");
    };
    let root = folder("retry");
    let file = root.join(sample.file_name().expect("a name"));
    let text = format!(
        "[host.extensions.retry]\nlibrary = {}\nprovider = \"sample_extension\"\n",
        serde_json::to_string(&file.display().to_string()).expect("text")
    );
    let missing = Config::from_str_in(&text, &root).expect("parses");
    assert!(
        loaded(&missing).iter().all(|(each, _)| each != "retry"),
        "there is no file to open"
    );
    std::fs::copy(&sample, &file).expect("the library is put there");
    let present = Config::from_str_in(&text, &root).expect("parses");
    assert!(
        loaded(&present).iter().any(|(each, _)| each == "retry"),
        "a failure was kept"
    );
}

// An installed library whose files changed is refused on every path that opens one, before the cache or the loader is reached.

/// What the Store records for a folder: its tree digest, read with the limits the installer reads with.
fn pin_of(dir: &Path) -> String {
    let limits = coqui_aos::Settings::default()
        .tree_bytes(coqui_aos::Limit::at(256 * 1024 * 1024))
        .file_bytes(coqui_aos::Limit::at(256 * 1024 * 1024));
    coqui_aos::tree_digest(&coqui_aos::StdFs, dir, &limits)
        .expect("a digest")
        .digest
        .to_string()
}

/// The native sample extension copied into a folder of its own and named in a canoa.cfg with the digest of that folder, as the
/// Store records it; the folder, and the canoa.cfg's text.
fn installed_sample(name: &str) -> (PathBuf, PathBuf, String) {
    let Some(sample) = native_sample() else {
        panic!("build the examples first: cargo build -p canoa-host --examples");
    };
    let root = folder(name);
    let kept = root.join(name);
    std::fs::create_dir_all(&kept).expect("a folder");
    let library = kept.join(sample.file_name().expect("a name"));
    std::fs::copy(&sample, &library).expect("the library");
    let text = format!(
        "[host.extensions.{name}]\nlibrary = {}\nprovider = \"sample_extension\"\npin = \"{}\"\nroot = {}\n",
        serde_json::to_string(&library.display().to_string()).expect("text"),
        pin_of(&kept),
        serde_json::to_string(&kept.display().to_string()).expect("text"),
    );
    (root, kept, text)
}

/// A canoa.cfg with the native sample recorded as an installed extension, under its own SHA-256 when `good` and another when
/// not, and `entry`, whose LIBRARY is that file. A real library: an opener that does not check it loads it.
pub(crate) fn sample_entry(name: &str, good: bool, entry: &str) -> (PathBuf, Config) {
    let Some(sample) = native_sample() else {
        panic!("build the examples first: cargo build -p canoa-host --examples");
    };
    let root = folder(name);
    let kept = root.join(sample.file_name().expect("a name"));
    std::fs::copy(&sample, &kept).expect("the library");
    let digest = if good {
        data_encoding::HEXLOWER.encode(&<sha2::Sha256 as sha2::Digest>::digest(
            std::fs::read(&kept).expect("the library"),
        ))
    } else {
        "00".repeat(32)
    };
    let library = serde_json::to_string(&kept.display().to_string()).expect("text");
    let text = format!(
        "[host.extensions.installed]\nlibrary = {library}\nprovider = \"sample_extension\"\nsha256 = \"{digest}\"\n\n{}",
        entry.replace("LIBRARY", &library)
    );
    let config = Config::from_str_in(&text, &root).expect("parses");
    (root, config)
}

#[test]
fn every_command_that_opens_a_harness_entry_refuses_a_changed_library() {
    let (root, config) = sample_entry(
        "checked_commands",
        false,
        "[host.agents.sample]\nharness = \"sample_harness\"\nlibrary = LIBRARY\n",
    );
    let refused = "changed after it was installed";
    let entry = config.entry("sample").expect("the entry");
    let why = crate::options::harness_of(
        entry,
        crate::makers::Makers::of(&config),
        &config.extensions,
    )
    .expect_err("no harness of a changed library");
    assert!(why.contains(refused), "options: {why}");
    let accounts = crate::accounts::Accounts::open(&config, &root.join("home")).expect("accounts");
    let why = crate::options::usage_in_folder(&config, "sample_harness", &root, &accounts)
        .expect_err("no usage of a changed library");
    assert!(why.contains(refused), "usage: {why}");
    let failed = crate::accounts::commands::provider_for(&config, "sample_harness")
        .expect_err("no accounts of a changed library");
    assert!(failed.why.contains(refused), "accounts: {}", failed.why);
    let _ = std::fs::remove_dir_all(root);
}

/// A file beside the library: the library's own size and time do not move, so only the digest tells.
fn tamper(kept: &Path) {
    std::fs::write(kept.join("added.txt"), b"changed").expect("changed");
}

fn extension_of(config: &Config, name: &str) -> crate::config::Extension {
    config
        .extensions
        .iter()
        .find(|each| each.name == name)
        .cloned()
        .unwrap_or_else(|| panic!("{name} is named"))
}

fn changed_entry_config() -> (PathBuf, Config) {
    let root = folder("checked_entry");
    std::fs::write(root.join("sample.dll"), b"changed").expect("an inert file");
    let digest = "00".repeat(32);
    let config = Config::from_str_in(
        &format!(
            r#"
[host.extensions.installed]
library = "sample.dll"
provider = "sample_extension"
sha256 = "{digest}"

[host.agents.sample]
harness = "sample_harness"
library = "sample.dll"
transport = "sample_transport"
transport_library = "sample.dll"
listen = "sample"
"#
        ),
        &root,
    )
    .expect("the config");
    (root, config)
}

#[test]
fn a_changed_entry_agent_library_is_refused_before_loading() {
    let (root, config) = changed_entry_config();
    let crate::config::EntryKind::Harness { origin, .. } = &config.entries[0].kind else {
        panic!("a harness entry");
    };
    let checked = config.checked_origin(origin.as_ref());
    let result = crate::kind::registry(checked.as_ref());
    std::fs::remove_dir_all(root).expect("remove the fixture");
    assert!(matches!(
        result,
        Err(crate::ProviderError::Tampered { name, library, .. })
            if name == "installed" && library.ends_with("sample.dll")
    ));
}

#[test]
fn a_changed_entry_transport_library_is_refused_before_loading() {
    let (root, config) = changed_entry_config();
    let crate::config::Listen::Transport(spec) = &config.entries[0].listen else {
        panic!("a transport entry");
    };
    let checked = config.checked_origin(spec.origin.as_ref());
    let result = crate::transport::Listening::start(
        &spec.id,
        checked.as_ref(),
        spec.settings.as_ref(),
        &spec.endpoint,
    );
    std::fs::remove_dir_all(root).expect("remove the fixture");
    assert!(matches!(
        result,
        Err(error) if error.contains("extension installed") && error.contains("sample.dll")
    ));
}

#[test]
fn a_changed_entry_library_is_refused_when_reading_setting_sources() {
    let (root, _) = changed_entry_config();
    let digest = "00".repeat(32);
    let result = Config::from_str_in(
        &format!(
            r#"
[host.extensions.installed]
library = "sample.dll"
provider = "sample_extension"
sha256 = "{digest}"

[host.agents.sample]
harness = "sample_harness"
library = "sample.dll"
setting_sources = ["project"]
"#
        ),
        &root,
    );
    std::fs::remove_dir_all(root).expect("remove the fixture");
    assert!(matches!(
        result,
        Err(error) if error.to_string().contains("extension installed")
            && error.to_string().contains("sample.dll")
    ));
}

#[test]
fn a_changed_entry_library_in_the_installed_tree_uses_the_tree_check() {
    let root = folder("checked_tree_member");
    let installed = root.join("installed");
    std::fs::create_dir(&installed).expect("an installed tree");
    std::fs::write(installed.join("entry.dll"), b"recorded").expect("an inert library");
    std::fs::write(installed.join("transport.dll"), b"recorded").expect("an inert transport");
    let pin = pin_of(&installed);
    std::fs::write(installed.join("transport.dll"), b"changed").expect("changed");
    let config = Config::from_str_in(
        &format!(
            r#"
[host.extensions.installed]
library = "installed/entry.dll"
provider = "sample_extension"
root = "installed"
pin = "{pin}"

[host.agents.sample]
harness = "sample_harness"
library = "installed/transport.dll"
"#
        ),
        &root,
    )
    .expect("the config");
    let crate::config::EntryKind::Harness { origin, .. } = &config.entries[0].kind else {
        panic!("a harness entry");
    };
    let checked = config.checked_origin(origin.as_ref());
    let result = crate::kind::registry(checked.as_ref());
    std::fs::remove_dir_all(root).expect("remove the fixture");
    assert!(matches!(
        result,
        Err(crate::ProviderError::Tampered { name, library, .. })
            if name == "installed" && library.ends_with("transport.dll")
    ));
}

#[test]
fn a_changed_speech_table_library_is_refused_before_loading() {
    let root = folder("checked_speech");
    std::fs::write(root.join("sample.dll"), b"changed").expect("an inert file");
    let digest = "00".repeat(32);
    let cfg = root.join("canoa.cfg");
    std::fs::write(
        &cfg,
        format!(
            r#"
[host.extensions.installed]
library = "sample.dll"
provider = "sample_extension"
sha256 = "{digest}"
"#
        ),
    )
    .expect("the config");
    let store = crate::config_store::FileStore::at(&cfg);
    let table = serde_json::json!({"provider": "sample_speech", "library": "sample.dll"});
    let result = crate::speech_scripts::registry_of(&table, &root, Some(&store));
    std::fs::remove_dir_all(root).expect("remove the fixture");
    assert!(matches!(
        result,
        Err(why) if why.contains("extension installed") && why.contains("sample.dll")
    ));
}

#[test]
fn a_changed_provider_entry_library_is_refused_before_loading() {
    let root = folder("checked_provider");
    std::fs::write(root.join("sample.dll"), b"changed").expect("an inert file");
    let digest = "00".repeat(32);
    let config = Config::from_str_in(
        &format!(
            r#"
[host.extensions.installed]
library = "sample.dll"
provider = "sample_extension"
sha256 = "{digest}"

[host.providers.sample]
library = "sample.dll"
provider = "sample_provider"
"#
        ),
        &root,
    )
    .expect("the config");
    let crate::config::EntryKind::Provider {
        origin, provider, ..
    } = &config.entries[0].kind
    else {
        panic!("a provider entry");
    };
    let checked = super::Checked::configured(origin, &config.extensions);
    let mut options = crate::ProviderOptions::new(checked.origin().clone(), provider.clone());
    options.extensions = checked.proofs();
    let result = crate::provider::check_load(&options);
    std::fs::remove_dir_all(root).expect("remove the fixture");
    assert!(matches!(
        result,
        Err(crate::ProviderError::Tampered { name, library, .. })
            if name == "installed" && library.ends_with("sample.dll")
    ));
}

#[test]
fn a_library_that_changed_after_it_was_installed_is_refused_with_a_typed_error_whatever_the_cache_holds()
 {
    use super::{Checked, OpenError, open};
    let (root, kept, text) = installed_sample("tamper_open");
    let config = Config::from_str_in(&text, &root).expect("parses");
    let extension = extension_of(&config, "tamper_open");
    let first = open(&Checked::extension(&extension)).expect("the library as installed opens");
    tamper(&kept);
    // The registry is in the cache under a key the change does not move: the check comes before the cache.
    let Err(OpenError::Tampered(refused)) = open(&Checked::extension(&extension)) else {
        panic!("a changed library was handed out");
    };
    assert_eq!(refused.name, "tamper_open");
    assert!(
        refused.library.contains("tamper_open"),
        "it names the library: {}",
        refused.library
    );
    assert!(
        refused
            .to_string()
            .contains("changed after it was installed"),
        "{refused}"
    );
    drop(first);
}

#[test]
fn a_package_of_scripts_that_changed_after_it_was_installed_is_refused_with_a_typed_error() {
    use super::{Checked, OpenError, open};
    let root = folder("tamper_js");
    let notes = package(&root, "tamper_js", "tamper_js_type");
    let dirs = serde_json::to_string(&notes.display().to_string()).expect("text");
    let text = format!(
        "[host.extensions.tamper_js]\nsource = \"bundled:js\"\nsource_settings = {{ dirs = [{dirs}] }}\nprovider = \"tamper_js_notes\"\npin = \"{}\"\nroot = {dirs}\n",
        pin_of(&notes)
    );
    let config = Config::from_str_in(&text, &root).expect("parses");
    let extension = extension_of(&config, "tamper_js");
    open(&Checked::extension(&extension)).expect("the package as installed opens");
    let module = notes.join("tamper_js.js");
    let mut source = std::fs::read_to_string(&module).expect("the module");
    source.push_str("// changed\n");
    std::fs::write(&module, source).expect("changed");
    assert!(matches!(
        open(&Checked::extension(&extension)),
        Err(OpenError::Tampered(refused)) if refused.name == "tamper_js"
    ));
}

#[test]
fn a_source_that_reads_an_installed_folder_is_checked_however_its_entry_is_written() {
    use super::{Checked, OpenError, open};
    let root = folder("checked_source");
    let notes = package(&root, "tamper_read", "tamper_read_type");
    let own = package(&root, "own_read", "own_read_type");
    let text = |path: &Path| serde_json::to_string(&path.display().to_string()).expect("text");
    let installed = format!(
        "[host.extensions.tamper_read]\nsource = \"bundled:js\"\nsource_settings = {{ dirs = [{dirs}] }}\nprovider = \"tamper_read_notes\"\npin = \"{}\"\nroot = {dirs}\n",
        pin_of(&notes),
        dirs = text(&notes),
    );
    let checked = |settings: String| {
        let config = Config::from_str_in(
            &format!(
                "{installed}[host.providers.sample]\nsource = \"bundled:js\"\nsource_settings = {{ {settings} }}\nprovider = \"sample\"\n"
            ),
            &root,
        )
        .expect("parses");
        let crate::config::EntryKind::Provider { origin, .. } = &config.entries[0].kind else {
            panic!("a provider entry");
        };
        Checked::configured(origin, &config.extensions)
    };
    let mut entries = vec![
        format!("dirs = [{}, {}]", text(&own), text(&notes)),
        format!("dirs = [{}], other = \"setting\"", text(&notes)),
        format!("dirs = [{}]", text(&notes.join("sdk"))),
        format!("manifests = [{}]", text(&notes.join("tamper_read.guatiao"))),
        format!("dirs = [{}], paths = [{}]", text(&own), text(&notes)),
        format!("dirs = [{}], import_dirs = [{}]", text(&own), text(&notes)),
    ];
    if cfg!(windows) {
        let upper = notes.display().to_string().to_uppercase();
        entries.push(format!("dirs = [{}]", text(Path::new(&upper))));
    }
    for settings in &entries {
        assert_eq!(checked(settings.clone()).proofs().len(), 1, "{settings}");
    }
    let persons = format!("dirs = [{}]", text(&own));
    assert!(
        checked(persons.clone()).proofs().is_empty(),
        "the person's own"
    );
    std::fs::write(notes.join("added.js"), "// changed\n").expect("changed");
    for settings in &entries {
        assert!(
            matches!(
                open(&checked(settings.clone())),
                Err(OpenError::Tampered(refused)) if refused.name == "tamper_read"
            ),
            "{settings}"
        );
    }
    open(&checked(persons)).expect("the person's own still opens");
    std::fs::remove_dir_all(root).expect("remove the fixture");
}

#[cfg(windows)]
#[test]
fn a_member_of_an_installed_folder_written_in_another_case_is_that_member() {
    use super::{OpenError, open};
    let root = folder("checked_case");
    let installed = root.join("installed");
    std::fs::create_dir(&installed).expect("an installed tree");
    std::fs::write(installed.join("entry.dll"), b"recorded").expect("an inert library");
    std::fs::write(installed.join("transport.dll"), b"recorded").expect("an inert transport");
    let config = Config::from_str_in(
        &format!(
            "[host.extensions.installed]\nlibrary = \"installed/entry.dll\"\nprovider = \"sample_extension\"\nroot = \"installed\"\npin = \"{}\"\n\n\
             [host.agents.sample]\nharness = \"sample_harness\"\nlibrary = \"installed/Transport.DLL\"\n",
            pin_of(&installed)
        ),
        &root,
    )
    .expect("the config");
    let crate::config::EntryKind::Harness { origin, .. } = &config.entries[0].kind else {
        panic!("a harness entry");
    };
    let checked = config.checked_origin(origin.as_ref()).expect("an origin");
    let result = open(&checked);
    std::fs::remove_dir_all(root).expect("remove the fixture");
    // The check passes, so it is the loader that has its say about a file that is no library.
    assert!(
        matches!(result, Err(OpenError::Load(_))),
        "{:?}",
        result.err()
    );
}

#[test]
fn a_library_that_changed_after_it_was_installed_reaches_no_list_no_generation_and_no_store() {
    let (root, kept, text) = installed_sample("tamper_paths");
    let good = Config::from_str_in(&text, &root).expect("parses");
    // The host starts with the library and publishes it as a generation, as a hot load does.
    let generations = Generations::new(&config_of(&root, &[]));
    let published = generations.extend(&good).expect("added");
    assert_eq!(published.added, ["tamper_paths"]);
    assert!(generations.current().holds("tamper_paths"));

    tamper(&kept);
    // Every reading of canoa.cfg after the change: the lists of providers, the next generation and the Store's types.
    let after = Config::from_str_in(&text, &root).expect("parses");
    assert!(
        loaded(&after)
            .iter()
            .all(|(each, _)| each != "tamper_paths"),
        "the lists offer a changed library"
    );
    let next = generations.extend(&after).expect("published");
    assert_eq!(
        next.removed,
        ["tamper_paths"],
        "the next generation keeps it"
    );
    assert!(!generations.current().holds("tamper_paths"));
    let programs = crate::store::programs::Programs::new(
        crate::store::shelf::Shelf::unchecked(root.join("programs")),
        crate::store::registry::built_in().expect("the built-in stores"),
    );
    let stores = crate::control::stores::Stores::new(Arc::new(programs), Vec::new())
        .extended(&after.extensions);
    assert!(
        stores.added_type_ids().is_empty(),
        "the Store lists the types of a changed library: {:?}",
        stores.added_type_ids()
    );
}

#[test]
fn a_changed_library_is_refused_each_time_asked_and_loads_again_once_it_is_as_installed() {
    let (root, kept, text) = installed_sample("tamper_again");
    tamper(&kept);
    let config = Config::from_str_in(&text, &root).expect("parses");
    for _ in 0..3 {
        assert!(
            loaded(&config)
                .iter()
                .all(|(each, _)| each != "tamper_again")
        );
        let again = Config::from_str_in(&text, &root).expect("parses");
        assert!(
            loaded(&again)
                .iter()
                .all(|(each, _)| each != "tamper_again")
        );
    }
    std::fs::remove_file(kept.join("added.txt")).expect("put back");
    let restored = Config::from_str_in(&text, &root).expect("parses");
    assert!(
        loaded(&restored)
            .iter()
            .any(|(each, _)| each == "tamper_again")
    );
}
