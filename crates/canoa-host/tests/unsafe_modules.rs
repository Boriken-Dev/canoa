//! The modules that opt out of `deny(unsafe_code)` are the ones the documentation names: a new one has to be written down
//! with its reason where a reader looks for it, and a name that stays after its module is gone is dropped.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::fs;
use std::path::{Path, PathBuf};

/// Each module with an `allow(unsafe_code)` of its own, by the path the documentation gives it.
const MODULES: [&str; 9] = [
    "awake.rs",
    "free_memory.rs",
    "network/stop_listening.rs",
    "replace.rs",
    "run/detach.rs",
    "spawn/pty.rs",
    "test_isolation.rs",
    "terminal/pty_windows.rs",
    "usage_splice/members/win32.rs",
];

/// The source files under `dir` that hold an `allow(unsafe_code...)`, as paths relative to `base` with `/`.
fn allowing(base: &Path, dir: &Path, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            allowing(base, &path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let text = fs::read_to_string(&path).unwrap_or_default();
            let opens = text.lines().enumerate().any(|(index, line)| {
                let line = line.trim_start();
                line.contains("allow(unsafe_code")
                    || (line.starts_with("unsafe_code,")
                        && text
                            .lines()
                            .nth(index.wrapping_sub(1))
                            .is_some_and(|before| before.trim_end().ends_with("allow(")))
            });
            if opens {
                let relative = path.strip_prefix(base).unwrap_or(&path);
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

/// The module a file with an `allow(unsafe_code)` belongs to: `usage_splice/members.rs` allows it for `members/win32.rs`.
fn module_of(file: &str) -> &str {
    match file {
        "usage_splice/members.rs" => "usage_splice/members/win32.rs",
        other => other,
    }
}

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_modules_that_allow_unsafe_code_are_the_ones_written_down() {
    let src = manifest().join("src");
    let mut files = Vec::new();
    allowing(&src, &src, &mut files);
    let mut modules: Vec<&str> = files.iter().map(|file| module_of(file)).collect();
    modules.sort_unstable();
    let mut expected = MODULES.to_vec();
    expected.sort_unstable();
    assert_eq!(
        modules, expected,
        "a module that opts out of deny(unsafe_code) is added to MODULES here, to this crate's AGENTS.md and to the root AGENTS.md"
    );
}

/// The module of `canoa-whispercpp` that opts out of `deny(unsafe_code)`: a memory map of the weights and ggml's quantizer.
const WHISPER_MODULE: &str = "native.rs";

#[test]
fn the_whisper_cpp_crate_allows_unsafe_code_in_one_module_and_says_so() {
    let crate_dir = manifest()
        .join("..")
        .join("..")
        .join("extensions")
        .join("canoa-whispercpp");
    let src = crate_dir.join("src");
    if !src.is_dir() {
        return;
    }
    let mut files = Vec::new();
    allowing(&src, &src, &mut files);
    assert_eq!(
        files,
        [WHISPER_MODULE],
        "a module of canoa-whispercpp that opts out of deny(unsafe_code) is written down here, in its AGENTS.md and in the root AGENTS.md"
    );
    for (what, path) in [
        ("canoa-whispercpp's AGENTS.md", crate_dir.join("AGENTS.md")),
        (
            "the root AGENTS.md",
            manifest().join("..").join("..").join("AGENTS.md"),
        ),
    ] {
        let text = fs::read_to_string(&path).unwrap_or_default();
        assert!(
            text.contains(WHISPER_MODULE),
            "{what} does not name {WHISPER_MODULE}"
        );
    }
}

#[test]
fn the_crate_header_and_the_root_header_name_every_one() {
    let headers = [
        ("this crate's AGENTS.md", manifest().join("AGENTS.md")),
        (
            "the root AGENTS.md",
            manifest().join("..").join("..").join("AGENTS.md"),
        ),
    ];
    for (what, path) in headers {
        let Ok(text) = fs::read_to_string(&path) else {
            // A crate unpacked outside the repository has no root header to check.
            continue;
        };
        for module in MODULES {
            assert!(text.contains(module), "{what} does not name {module}");
        }
    }
}

/// Files of this crate that read a file of another folder of the repository on purpose, with the part of the path that
/// says which and why.
const OUTSIDE_THE_CRATE: [(&str, &str, &str); 2] = [
    (
        "src/web/office.rs",
        "clients/office/taskpane/",
        "the task pane's pages are the add-in's own and the host serves them from the binary",
    ),
    (
        "build.rs",
        "../canoa/build/names.rs",
        "the embedded pages resolve the same brand and defaults as the host",
    ),
];

/// The string literal that follows each `include_str!`, `include_bytes!`, `include!` and `#[path =` in `text`, whatever
/// whitespace rustfmt put before it.
fn referenced_paths(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for opener in ["include_str!", "include_bytes!", "include!", "#[path"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(opener) {
            let mut rest = text[from + at + opener.len()..].trim_start();
            from += at + opener.len();
            rest = if opener == "#[path" {
                match rest.strip_prefix('=') {
                    Some(after) => after.trim_start(),
                    None => continue,
                }
            } else {
                match rest.strip_prefix('(') {
                    Some(after) => after.trim_start(),
                    None => continue,
                }
            };
            if let Some(literal) = rest.strip_prefix('"')
                && let Some(end) = literal.find('"')
            {
                found.push(literal[..end].to_owned());
            }
        }
    }
    found
}

/// `path` as the folder of `file` reaches it, with `.` and `..` folded away; `None` for an absolute path.
fn resolve(file: &Path, path: &str) -> Option<PathBuf> {
    let relative = Path::new(path);
    if relative.is_absolute() {
        return None;
    }
    Some(normalize(&file.parent()?.join(relative)))
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[test]
fn a_split_include_is_read_like_a_one_line_one() {
    // Built in parts so this file does not name a path itself.
    let split = ["include_str", "!(\n    \"../../../../x/y.json\"\n)"].concat();
    let bytes = ["include_bytes", "!   (\"../a.bin\")"].concat();
    let path = ["#[path", "  =\n \"../../b.rs\"]"].concat();
    assert_eq!(
        referenced_paths(&format!("{split} {bytes} {path}")),
        ["../../../../x/y.json", "../a.bin", "../../b.rs"]
    );
    let file = Path::new("/r/crates/canoa-host/src/control/f.rs");
    assert_eq!(
        resolve(file, "../../../../x/y.json"),
        Some(PathBuf::from("/r/x/y.json"))
    );
}

#[test]
fn host_headers_have_no_overlong_lines_and_includes_stay_inside_crate() {
    let root = manifest();
    let mut headers = vec![root.join("AGENTS.md")];
    for entry in fs::read_dir(root.join("src")).expect("src") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            let candidate = path.join("AGENTS.md");
            if candidate.is_file() {
                headers.push(candidate);
            }
        }
    }
    for header in headers {
        let text = fs::read_to_string(&header).expect("read header");
        for (index, line) in text.lines().enumerate() {
            assert!(
                line.chars().count() <= 1500,
                "{}:{} exceeds 1500 chars ({})",
                header.display(),
                index + 1,
                line.chars().count()
            );
        }
    }

    fn walk_rs(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk_rs(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let mut rs_files = Vec::new();
    for dir in ["src", "tests", "examples"] {
        walk_rs(&root.join(dir), &mut rs_files);
    }
    rs_files.push(root.join("build.rs"));
    for file in rs_files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for path in referenced_paths(&text) {
            let Some(target) = resolve(&file, &path) else {
                continue;
            };
            if target.starts_with(normalize(&root)) {
                continue;
            }
            let relative = file
                .strip_prefix(&root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            let allowed = OUTSIDE_THE_CRATE
                .iter()
                .any(|(owner, prefix, _)| *owner == relative && path.contains(prefix));
            assert!(
                allowed,
                "{} includes {path}, which is outside crates/canoa-host",
                file.display()
            );
        }
    }

    let workspace = root.join("..").join("..");
    let src_sdk = workspace.join("bindings/js/canoa-sdk/src");
    let host_sdk = root.join("extensions/sdk");
    if src_sdk.is_dir() {
        for name in [
            "errors.js",
            "kinds.js",
            "model.js",
            "profile.js",
            "reach.js",
            "secret.js",
            "slots.js",
            "speech.js",
            "timers.js",
            "wait.js",
        ] {
            let want = fs::read(src_sdk.join(name)).expect("read sdk file");
            let have = fs::read(host_sdk.join(name)).expect("read host sdk copy");
            assert_eq!(
                have, want,
                "crates/canoa-host/extensions/sdk/{name} differs from bindings/js/canoa-sdk/src/{name}"
            );
        }
        // The copies of the extension crates that carry a script library.
        let bitwarden_sdk = workspace.join("extensions/canoa-bitwarden/script/bitwarden/sdk");
        for name in [
            "errors.js",
            "kinds.js",
            "model.js",
            "reach.js",
            "secret.js",
            "slots.js",
            "timers.js",
            "wait.js",
        ] {
            let want = fs::read(src_sdk.join(name)).expect("read sdk file");
            let have = fs::read(bitwarden_sdk.join(name)).expect("read the crate's sdk copy");
            assert_eq!(
                have, want,
                "extensions/canoa-bitwarden/script/bitwarden/sdk/{name} differs from bindings/js/canoa-sdk/src/{name}"
            );
        }
    }
}
