#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests walk files with std::fs"
)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Documented process-wide statics and `OnceLock` / `LazyLock` / `thread_local!` exceptions allowed in non-test code of
/// `canoa-host`: every exception is listed here by file and declaration.
/// Home-bound runtime state (such as `usage/read`'s allowance cache) belongs on `Control` or `Serving`, not here.
const ALLOWED: &[(&str, &str)] = &[
    // What holds this host up: one ledger for the process, which everything it runs takes holds on
    ("activity.rs", "static LEDGER:"),
    // The sessions whose background work a task follows, by session id, and how many: the spawner that reads a
    // program's stream knows only that id
    ("background.rs", "static WATCHED:"),
    ("background.rs", "static WATCHING:"),
    // Test builds only: the folder a test process's environment is pointed at, made once
    ("test_isolation.rs", "static STATE:"),
    // The environments and `[host.reach]` limits every reach lent to a provider is made over, set when the host starts to serve
    ("reach/lend.rs", "static INSTALLED:"),
    // Which secrets of the host's store each scope may read, replaced by each install of the table
    ("reach/secret.rs", "static STATE:"),
    // The words of this build's descriptions in other languages, merged once from the tables compiled in
    ("words.rs", "static ALL:"),
    // Test builds only: what the stand-in providers saw of the reach they were lent
    ("reach/seen.rs", "static SEEN:"),
    // What the loaded libraries contribute and `[host.env]`, read when canoa.cfg is read and the libraries or `[ext.ID]` change
    ("contributions.rs", "static CURRENT:"),
    // The files canoa.cfg was last read from, which a provider's `host_reach.config` read goes through
    ("contributions.rs", "static LAYERS:"),
    // What `[host.disabled]` leaves off, set when the host starts and when a generation of its libraries is published
    ("disabled.rs", "static CURRENT:"),
    // Every library this process opened: a native image is mapped once, with the host of the registry that loaded it first
    ("generation.rs", "static LIBRARIES:"),
    // Config serialization lock across file reads/rewrites
    // Whether the operating system's store answers, asked once for the process
    ("secrets/rests.rs", "static ONCE:"),
    // The vaults this process opened, which are told when another program changes a secret
    ("secrets/vault.rs", "static HERE:"),
    // The stored account a repeat sign-in on this thread reads, set only for the length of the provider's call
    ("accounts/login.rs", "thread_local! {"),
    ("accounts/login.rs", "static ACCOUNT:"),
    // A daemon's private-files folder name, unique among the folders this process makes
    ("daemons.rs", "static MADE:"),
    // Immutable default preset cell
    ("config/types.rs", "static EMPTY:"),
    // The reason an overlay folder of another layer is not taken, with the name of the configuration file in it
    ("config.rs", "static REASON:"),
    // Control channel dispatch table & lazy Stores cell on Control instances
    ("control.rs", "stores: OnceLock::new(),"),
    ("control/dispatch.rs", "pub(super) static ROUTES:"),
    // The models each account's key listed for dictation, kept for five minutes by home, service and account
    ("control/speech_offers.rs", "static KEPT:"),
    // The registry of the libraries this build carries, built once and shared by every speech-output call
    ("control/say.rs", "static CARRIED:"),
    // The addresses the loaded libraries say their programs reach, gathered process-wide as libraries load
    ("network.rs", "static PROGRAM_ENDPOINTS:"),
    // Monotonic counter ordering the Store job rows; one sequence across homes keeps any client's later-wins rule valid
    ("control/store_jobs.rs", "static REVISIONS:"),
    ("control/sign_ins.rs", "static REVISIONS:"),
    // Single-flight mDNS socket coordinator
    ("control/discover.rs", "static SLOT:"),
    ("control/discover.rs", "static DONE:"),
    // Per-instance lazy speech service discovery cells
    ("control/speech_offers.rs", "services: OnceLock::new(),"),
    // Per-lending cell for the configuration, so one lending reads it at most once
    ("control/speech_offers.rs", "loaded: OnceLock::new(),"),
    // Per-process delegation host/bridge callback cells (set by binary main)
    ("delegate.rs", "host: OnceLock::new(),"),
    ("delegate.rs", "url: OnceLock::new(),"),
    ("delegate.rs", "bridge: OnceLock::new(),"),
    // A run's own session: its rule, set once when the runner opens its seat
    ("delegate.rs", "run: OnceLock::new(),"),
    // The engine's task tools server, started on the first run task that needs it
    ("delegate.rs", "task_tools: OnceLock::new(),"),
    // One connection's account catalog, read the first time a session's models are scoped
    ("model_scope.rs", "asked: OnceLock::new(),"),
    // Where this run of the host serves its web page, set once its listener is bound; one per run.
    ("serve/bind.rs", "web_app: std::sync::OnceLock::new(),"),
    // The numbers of an offered agent's sequences, given once and kept when the offer is made again
    ("kind.rs", "sources: Arc::new(OnceLock::new()),"),
    // Generated canoa-kinds temp descriptor file & anycfg format registry
    ("descriptions.rs", "static FILE:"),
    ("format.rs", "static FORMATS:"),
    // Bundled vendor gateways and account makers
    ("gateways.rs", "static OFFERED:"),
    ("gateways.rs", "static EXTRA_OFFERS:"),
    ("makers.rs", "static OFFERED:"),
    // The copies of TypeScript libraries made so far, which map a position in their JavaScript back to the TypeScript
    ("typescript.rs", "static COPIES:"),
    // Counter that gives each file made beside another a name of its own
    ("replace.rs", "static NEXT:"),
    // Process tracing stderr ring buffer for control diagnostics
    ("host_log.rs", "static LINES:"),
    // Process-wide network settings snapshot & proxy CA authorities
    ("network.rs", "static INSTALLED:"),
    ("network/proxy_ca.rs", "static AUTHORITIES:"),
    ("network/session.rs", "static REGISTRY:"),
    ("network/routes.rs", "static STATE:"),
    ("network/routes.rs", "static HELD:"),
    ("network/routes.rs", "static KEPT:"),
    // The commands running in the process, and the programs of the routes of those that run no host
    ("network/routes.rs", "static COMMANDS:"),
    // The programs of the host whose route the thread is opening, set for the life of that thread
    ("network/routes/command.rs", "std::thread_local! {"),
    ("network/routes/command.rs", "static OPENING:"),
    // Where those routes are read again from, and the revision of canoa.cfg they were last made of
    ("network/routes/follow.rs", "static FOLLOWED:"),
    // The account this thread works for and the way it leaves by, for the length of that work
    ("network/routes/way.rs", "thread_local! {"),
    ("network/routes/way.rs", "static UNDER:"),
    // The HTTP status and retry time of the usage reading on this thread.
    ("network/reader.rs", "std::thread_local! {"),
    ("network/reader.rs", "static USAGE_RESPONSE:"),
    // What each connection of each verified peer unlocked, with its lease: process-wide like the leases, ended with the connection
    ("network/routes/unlocks.rs", "static UNLOCKED:"),
    // The request to end this process took, and the one thread that ends it: a process has one of each
    ("signals.rs", "static ASKED:"),
    ("signals.rs", "static ENDING:"),
    // The number each served link has, and the link the thread answering a request is answering for
    ("control/link.rs", "static NEXT:"),
    ("control/link.rs", "thread_local! {"),
    ("control/link.rs", "static CURRENT:"),
    ("network/session.rs", "static SESSIONS:"),
    // Short-lived provider model probe / pool turn caches & cursors
    ("options.rs", "static PROBED:"),
    // The models each account's provider listed, kept ten minutes under a key that moves with the account, canoa.cfg and the host's accounts
    ("options.rs", "static LISTED_MODELS:"),
    ("pools/gather.rs", "static LISTED:"),
    ("pools/gather.rs", "static REPORTED:"),
    ("pools/policy.rs", "static MEMORY:"),
    // The round-robin memory every role of the process shares, and the per-hub cells the host fills once it can move sessions
    ("roles.rs", "pub(crate) static MEMORY:"),
    ("roles/hub.rs", "backing: OnceLock::new(),"),
    // The home's seats, given to the hub once when the host starts
    ("roles/hub.rs", "book: OnceLock::new(),"),
    ("roles/hub.rs", "opener: OnceLock::new(),"),
    // What the setup reads moved: a counter and the condition its watcher waits on, process-wide like the parts that say it
    ("setup.rs", "static MOVES:"),
    ("setup.rs", "static MOVED:"),
    // The supervisor the setup's ground looks at, set once the host has made it; one cell for each ground
    ("setup/ground.rs", "daemons: OnceLock::new(),"),
    // The seats whose readings the usage reads of this thread go through, set only for the length of one decision,
    // and the refusal details attached to a limit write on this thread for the length of that call
    ("run/readings.rs", "thread_local! {"),
    ("run/readings.rs", "static THROUGH:"),
    ("run/readings.rs", "static LIMIT_NOTE:"),
    // The secret book every read of a stored secret goes through, installed when the host starts to serve
    ("stored_secrets.rs", "static BOOK:"),
    // Bundled JS script bundles & interpreter/overlay/version caches
    ("profile/bundled.rs", "static BUNDLE:"),
    ("profile/hosted/cache.rs", "static INTERPRETERS:"),
    ("profile/hosted/cache.rs", "static OVERLAYS:"),
    ("profile/hosted/cache.rs", "static ONCE:"),
    ("profile/hosted/private.rs", "made: OnceLock::new(),"),
    ("profile/hosted/private.rs", "held: OnceLock::new(),"),
    ("profile/items.rs", "static KEPT:"),
    ("profile/needs.rs", "static VERSIONS:"),
    ("provider.rs", "static JS:"),
    ("scope.rs", "thread_local! {"),
    ("scope.rs", "static HOST_OWN:"),
    ("scripts.rs", "static ROOT:"),
    // The home's Noise key, given once to a hub whose own identity is another
    ("secrets.rs", "door: OnceLock::new(),"),
    ("secrets/bundled.rs", "static BUNDLE:"),
    // A test-only stand-in safe, keyed by tag so two hosts in one process do not share an unlock
    ("secrets/safe.rs", "static SAFES:"),
    ("sources.rs", "static SAID:"),
    ("sources.rs", "static VERIFIED:"),
    ("sources.rs", "static VERIFY_COPIES:"),
    // Process-wide fork/exec FD inheritance guard & detached starter handle
    ("spawn/apart.rs", "static FORK_GATE:"),
    ("spawn/apart.rs", "static PREPARE:"),
    ("spawn/apart.rs", "static STARTER:"),
    // Bundled speech and catalog source JS registries
    ("speech_scripts.rs", "static BUNDLE:"),
    ("speech_scripts.rs", "static BUNDLED:"),
    ("store/mcp.rs", "backend: OnceLock::new(),"),
    // Bundled agent vendor registry & interned metadata
    ("vendors.rs", "static KEPT:"),
    ("vendors.rs", "static BUNDLED:"),
    ("vendors.rs", "static KEPT_PROVIDERS:"),
    ("vendors.rs", "static BUNDLED_PROVIDERS:"),
    // Embedded web site assets & file entity-tag cache
    ("web/assets.rs", "pub(super) static BUILT:"),
    ("web/assets.rs", "static TAGS:"),
];

/// The same of `canoa-guacara`, whose vaults the host opens.
const ALLOWED_OF_VAULTS: &[(&str, &str)] = &[
    // The vaults opened for the entries, so that one unlocked for a call is open for the next
    ("vault.rs", "static KEPT:"),
    // One registry of the providers linked there, by which an opened vault is found again
    ("offered.rs", "static BUILT_IN:"),
];

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "tests") {
                continue;
            }
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "tests.rs"
                || name.ends_with("_tests.rs")
                || name == "statics_tests.rs"
                || name == "real_store.rs"
                || name == "contract.rs"
                || name == "standin.rs"
            {
                continue;
            }
            out.push(path);
        }
    }
}

fn is_static_decl(trimmed: &str) -> bool {
    trimmed.starts_with("static ")
        || trimmed.starts_with("pub static ")
        || trimmed.starts_with("pub(crate) static ")
        || trimmed.starts_with("pub(super) static ")
        || trimmed.contains("OnceLock::new")
        || trimmed.contains("LazyLock::new")
        || trimmed.contains("thread_local!")
}

#[test]
fn non_test_statics_are_all_documented_and_allowlisted() {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    check(&own.join("src"), ALLOWED);
    let vaults = own.join("../../extensions/canoa-guacara/src");
    check(&vaults, ALLOWED_OF_VAULTS);
}

fn check(src: &Path, allowed: &[(&'static str, &'static str)]) {
    let mut files = Vec::new();
    collect_rs(src, &mut files);
    files.sort();

    let mut seen_patterns = BTreeSet::new();
    let mut unexpected = Vec::new();

    for path in &files {
        let rel = path
            .strip_prefix(src)
            .expect("under src")
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(path).expect("read source file");
        let lines: Vec<&str> = text.lines().collect();
        let mut skipping_test_item = false;
        let mut skip_saw_brace = false;
        let mut skip_depth: i32 = 0;

        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if skipping_test_item {
                for ch in trimmed.chars() {
                    if ch == '{' {
                        skip_saw_brace = true;
                        skip_depth += 1;
                    } else if ch == '}' {
                        skip_depth -= 1;
                    } else if ch == ';' && !skip_saw_brace {
                        skipping_test_item = false;
                        break;
                    }
                }
                if skip_saw_brace && skip_depth <= 0 {
                    skipping_test_item = false;
                    skip_saw_brace = false;
                    skip_depth = 0;
                }
                continue;
            }
            if trimmed.starts_with("#[cfg(test)]") {
                skipping_test_item = true;
                skip_saw_brace = false;
                skip_depth = 0;
                let rest = trimmed.trim_start_matches("#[cfg(test)]").trim();
                for ch in rest.chars() {
                    if ch == '{' {
                        skip_saw_brace = true;
                        skip_depth += 1;
                    } else if ch == '}' {
                        skip_depth -= 1;
                    } else if ch == ';' && !skip_saw_brace {
                        skipping_test_item = false;
                        break;
                    }
                }
                if skip_saw_brace && skip_depth <= 0 {
                    skipping_test_item = false;
                    skip_saw_brace = false;
                    skip_depth = 0;
                }
                continue;
            }
            if trimmed.starts_with("//") || !is_static_decl(trimmed) {
                continue;
            }
            let matched = allowed
                .iter()
                .filter(|(allowed_file, pat)| *allowed_file == rel && trimmed.contains(*pat))
                .copied()
                .collect::<Vec<_>>();
            if matched.is_empty() {
                unexpected.push(format!("{rel}:{}: {trimmed}", idx + 1));
            } else {
                for entry in matched {
                    seen_patterns.insert(entry);
                }
                if trimmed.contains("static ") {
                    let has_doc = (idx.saturating_sub(4)..idx)
                        .chain(idx.saturating_add(1)..(idx + 3).min(lines.len()))
                        .any(|j| lines[j].trim().starts_with("///"));
                    assert!(
                        has_doc,
                        "allowlisted static lacks a `///` doc comment explaining its process-wide role: {rel}:{}: {trimmed}",
                        idx + 1
                    );
                }
            }
        }
    }

    assert!(
        unexpected.is_empty(),
        "undocumented process-wide static / OnceLock / LazyLock / thread_local! found in {}:\n{}",
        src.display(),
        unexpected.join("\n")
    );

    let stale: Vec<String> = allowed
        .iter()
        .filter(|entry| !seen_patterns.contains(*entry))
        .map(|(f, p)| format!("{f} ({p})"))
        .collect();
    assert!(
        stale.is_empty(),
        "stale entries in statics_tests::ALLOWED:\n{}",
        stale.join("\n")
    );
}
