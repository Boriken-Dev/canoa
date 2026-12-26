//! Nothing a test starts listens beyond loopback on Windows. The firewall there asks the person at the screen about each new
//! program file that does, and every build makes a new one. A test that must listen so is
//! `#[cfg_attr(windows, ignore = "listens beyond loopback, ...")]`; an mDNS search counts, since it binds UDP 5353 on every
//! address. This reads the sources, so it takes rustfmt's layout: an item ends at the `}` in the column it started in.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Test code that names every address, or a search, and opens nothing beyond loopback: the file, the function and why.
const OPENS_NOTHING: &[(&str, &str, &str)] = &[
    (
        "crates/canoa-ffi/tests/abi.rs",
        "the_bridge_librarys_commands_are_refused_as_a_job",
        "`discover` is refused as a job",
    ),
    (
        "crates/canoa-host/src/config/tests.rs",
        "listening_beyond_loopback_is_plain_configuration",
        "reads settings",
    ),
    (
        "crates/canoa-host/src/config/tests.rs",
        "the_web_table_takes_its_defaults_and_paths_from_the_files_directory",
        "reads settings",
    ),
    (
        "crates/canoa-host/src/config/tests.rs",
        "plain_http_beyond_loopback_is_refused",
        "reads settings",
    ),
    (
        "crates/canoa-host/src/config/tests.rs",
        "the_add_in_admits_its_own_page_only_when_asked_and_only_on_loopback",
        "reads settings",
    ),
    (
        "crates/canoa-host/src/delegate/tests/bridge.rs",
        "it_refuses_a_missing_address_a_missing_token_and_any_address_that_is_not_loopback",
        "judges a URL that is dialled, not listened on",
    ),
    (
        "crates/canoa-host/src/serve/door.rs",
        "the_web_origin_names_the_scheme_the_server_speaks_and_a_loopback_for_an_unspecified_address",
        "names an address, binds none",
    ),
    (
        "crates/canoa-host/src/web/tests.rs",
        "plain_http_beyond_loopback_is_refused",
        "refused before the bind",
    ),
    (
        "crates/canoa-host/tests/bridge_commands.rs",
        "forward_refuses_a_listener_that_is_not_loopback",
        "refused before the bind",
    ),
    (
        "crates/canoa-host/tests/host.rs",
        "check_prints_entries_and_a_bad_configuration_exits_2",
        "`check` binds nothing",
    ),
    (
        "crates/canoa-host/tests/native.rs",
        "discover_nearby_is_refused_to_a_key_without_the_grant_and_a_seconds_that_is_not_a_number",
        "refused before any search",
    ),
    (
        "crates/canoa-host/tests/transport.rs",
        "plain_websocket_beyond_loopback_through_a_transport_needs_the_providers_setting",
        "refused before the bind",
    ),
    (
        "crates/canoa-host/tests/web.rs",
        "plain_http_beyond_loopback_is_refused_without_a_certificate",
        "refused before the bind",
    ),
    (
        "crates/canoa/tests/secret_kinds.rs",
        "the_kind_is_the_five_calls_two_that_lock_one_that_discovers_and_no_listing_of_values",
        "`discover` is a call of the secret kind",
    ),
];

/// A source folder compiled for Unix only, which its `mod` line in `lib.rs` says.
const UNIX_ONLY: &[&str] = &["crates/canoa-host/src/portal/"];

/// What the guard reads of one item: a function or a module.
struct Item {
    name: String,
    function: bool,
    head: usize,
    end: usize,
    /// The attributes before it, with no whitespace.
    attributes: String,
}

impl Item {
    fn holds(&self, line: usize) -> bool {
        (self.head..=self.end).contains(&line)
    }

    fn compiled_out_on_windows(&self) -> bool {
        [
            "cfg(unix)",
            "cfg(not(windows))",
            "cfg(all(test,unix",
            "cfg(target_os=\"linux\")",
        ]
        .iter()
        .any(|cfg| self.attributes.contains(cfg))
    }

    fn is_test(&self) -> bool {
        self.attributes.contains("#[test]") || self.attributes.contains("#[tokio::test")
    }

    fn ignored_on_windows(&self) -> bool {
        self.attributes.contains("cfg_attr(windows,ignore=")
    }
}

/// `line` as the head of a function or a module: its name, and whether it is a function.
fn head(line: &str) -> Option<(String, bool)> {
    let mut rest = line.trim_start();
    if let Some(after) = rest.strip_prefix("pub") {
        rest = match after.strip_prefix('(') {
            Some(scoped) => scoped.split_once(')')?.1,
            None => after,
        }
        .trim_start();
    }
    for word in ["const ", "async ", "unsafe "] {
        rest = rest.strip_prefix(word).unwrap_or(rest);
    }
    let (rest, function) = match rest.strip_prefix("fn ") {
        Some(rest) => (rest, true),
        None => (rest.strip_prefix("mod ")?, false),
    };
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    Some((name, function))
}

fn items(lines: &[&str]) -> Vec<Item> {
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let Some((name, function)) = head(line) else {
            continue;
        };
        let indent = &line[..line.len() - line.trim_start().len()];
        let one_line = line.ends_with(';') || (line.contains('{') && line.ends_with('}'));
        let end = if one_line {
            at
        } else {
            let close = format!("{indent}}}");
            (at + 1..lines.len())
                .find(|&n| lines[n] == close)
                .unwrap_or(lines.len() - 1)
        };
        let mut attributes = String::new();
        for before in lines[..at].iter().rev().map(|line| line.trim()) {
            if before.starts_with("//") {
                continue;
            }
            if before.is_empty() || before.ends_with([';', '{', '}']) {
                break;
            }
            attributes.insert_str(0, before);
        }
        attributes.retain(|c| !c.is_whitespace());
        found.push(Item {
            name,
            function,
            head: at,
            end,
            attributes,
        });
    }
    found
}

/// Whether `line` names every address of this machine, or starts an mDNS search.
fn opens_beyond_loopback(line: &str) -> bool {
    let any = line.match_indices("0.0.0.0").any(|(at, found)| {
        // `10.0.0.0/8` and a version number are not that address.
        let before = line[..at].chars().next_back();
        let after = line[at + found.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_digit() || c == '.')
            && !after.is_some_and(|c| c.is_ascii_digit())
    });
    any || [
        "[::]",
        "Ipv4Addr::UNSPECIFIED",
        "Ipv6Addr::UNSPECIFIED",
        "([0, 0, 0, 0],",
        "\"discover\"",
        "\"discover/nearby\"",
        "discover_report(",
        "ServiceDaemon",
    ]
    .iter()
    .any(|mark| line.contains(mark))
}

/// Whether `line` calls `name`.
fn calls(line: &str, name: &str) -> bool {
    line.match_indices(name).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
            && line[at + name.len()..].starts_with('(')
    })
}

/// Whether every line of `file` is test code: a test, an example, or a stand-in the tests run.
fn all_test_code(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    file.contains("/tests/")
        || file.contains("/examples/")
        || name == "tests.rs"
        || name.ends_with("_tests.rs")
        || name.ends_with("standin.rs")
        || name == "standins.rs"
}

/// The functions of the test code in `file` that open beyond loopback on Windows and are not ignored there. `seen` takes
/// the entries of [`OPENS_NOTHING`] that were needed.
fn offenders(file: &str, text: &str, seen: &mut BTreeSet<(String, String)>) -> Vec<String> {
    if UNIX_ONLY.iter().any(|folder| file.starts_with(folder))
        || text.lines().any(|line| line == "#![cfg(unix)]")
    {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let items = items(&lines);
    let out = |line: usize| {
        items
            .iter()
            .any(|item| item.holds(line) && item.compiled_out_on_windows())
    };
    let test_code = |line: usize| {
        all_test_code(file)
            || items
                .iter()
                .any(|item| item.holds(line) && item.attributes.contains("cfg(test)"))
            || items
                .iter()
                .any(|item| item.holds(line) && item.attributes.contains("cfg(all(test,"))
    };
    let listed = |name: &str| {
        OPENS_NOTHING
            .iter()
            .any(|(of, function, _)| *of == file && *function == name)
    };
    let innermost = |line: usize| {
        items
            .iter()
            .filter(|item| item.function && item.holds(line))
            .max_by_key(|item| item.head)
    };

    let mut found = Vec::new();
    let mut reaching = BTreeSet::new();
    for (at, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("//")
            || !opens_beyond_loopback(line)
            || !test_code(at)
            || out(at)
        {
            continue;
        }
        match innermost(at) {
            Some(item) if listed(&item.name) => {
                seen.insert((file.to_owned(), item.name.clone()));
            }
            Some(item) => {
                reaching.insert(item.name.clone());
            }
            None => found.push(format!("{file}:{} outside a function", at + 1)),
        }
    }

    if reaching.is_empty() {
        return found;
    }

    // A function that calls one that opens does so too.
    let mut called = BTreeSet::new();
    loop {
        let mut more = Vec::new();
        for (at, line) in lines.iter().enumerate() {
            let Some(item) = innermost(at).filter(|item| item.head != at) else {
                continue;
            };
            if line.trim_start().starts_with("//") || out(at) || listed(&item.name) {
                continue;
            }
            for name in reaching.iter().filter(|name| calls(line, name)) {
                called.insert(name.clone());
                more.push(item.name.clone());
            }
        }
        let before = reaching.len();
        reaching.extend(more);
        if reaching.len() == before {
            break;
        }
    }

    for item in items.iter().filter(|item| {
        item.function && reaching.contains(&item.name) && !item.compiled_out_on_windows()
    }) {
        // A helper is judged by the tests that call it; one that nothing here calls is judged itself.
        let answered = if item.is_test() {
            item.ignored_on_windows()
        } else {
            called.contains(&item.name)
        };
        if !answered {
            found.push(format!("{file}:{} {}", item.head + 1, item.name));
        }
    }
    found
}

/// The files under `dir` that end in one of `extensions`, without what a build or a package manager put there, and without
/// following a link: a desktop runner keeps links to the packages of the pub cache.
fn files(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let name = entry.file_name();
            if !["target", "node_modules", "build", ".dart_tool", "ephemeral"]
                .iter()
                .any(|skipped| name == *skipped)
            {
                files(&path, extensions, found);
            }
        } else if path
            .extension()
            .is_some_and(|extension| extensions.iter().any(|one| extension == *one))
        {
            found.push(path);
        }
    }
}

/// Each file under `folders` of the repository, by its path from the repository's root, with its text.
fn sources(folders: &[&str], extensions: &[&str]) -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for folder in folders {
        files(&root.join(folder), extensions, &mut found);
    }
    found.sort();
    found
        .iter()
        .map(|path| {
            let relative = path.strip_prefix(&root).unwrap_or(path);
            (
                relative.to_string_lossy().replace('\\', "/"),
                fs::read_to_string(path).unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn no_rust_test_opens_beyond_loopback_on_windows() {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for (file, text) in sources(&["crates", "extensions"], &["rs"]) {
        // This file names what it looks for.
        if file != "crates/canoa-host/tests/loopback_only.rs" {
            found.extend(offenders(&file, &text, &mut seen));
        }
    }
    assert!(
        found.is_empty(),
        "test code opens beyond loopback, which makes Windows Firewall ask on the screen: judge without the bind, use \
         loopback, ignore it on Windows, or list it in OPENS_NOTHING with why it opens nothing:\n{}",
        found.join("\n")
    );
    let stale: Vec<_> = OPENS_NOTHING
        .iter()
        .filter(|(file, function, _)| !seen.contains(&((*file).to_owned(), (*function).to_owned())))
        .collect();
    assert!(stale.is_empty(), "listed and no longer there: {stale:?}");
}

#[test]
fn every_listener_of_a_javascript_or_dart_test_names_loopback() {
    let mut found = Vec::new();
    for (file, text) in sources(&["clients", "bindings", "app"], &["js", "mjs", "dart"]) {
        // Node's datagram sockets are bound with `.bind`, which without an address is every address too.
        let datagrams = text.contains("node:dgram");
        for (at, line) in text.lines().enumerate() {
            let open = if file.ends_with(".dart") {
                let test = ["/test/", "/integration_test/", "app/tool/"]
                    .iter()
                    .any(|part| file.contains(part));
                test && (line.contains("InternetAddress.any")
                    || line.contains("'0.0.0.0'")
                    || line.contains("'::'"))
            } else {
                (line.contains(".listen(")
                    || datagrams && line.contains(".bind(")
                    || line.contains("WebSocketServer(") && line.contains("port"))
                    && !line.contains("127.0.0.1")
            };
            if open {
                found.push(format!("{file}:{}", at + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "a listener that names no loopback address is on every address, which makes Windows Firewall ask on the screen:\n{}",
        found.join("\n")
    );
}
