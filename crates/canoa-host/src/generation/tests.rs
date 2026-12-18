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
    let dir = std::env::temp_dir().join(format!(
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
        .registries()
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
        .registries()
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
