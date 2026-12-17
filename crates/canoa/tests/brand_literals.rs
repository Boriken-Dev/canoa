//! No string a program shows or returns spells the default brand's configuration file: it is `canoa::brand::CONFIG_FILE`, which a
//! build made from another brand file sets to that brand's name.
//!
//! The scan reads the sources of the whole checkout, so a crate packaged alone has nothing to check and passes.

use std::path::{Path, PathBuf};

/// The file the default brand names its configuration, in the case a message would spell it.
const DEFAULT_FILE: &str = "canoa.cfg";

/// Source files that keep it on purpose, with why.
const KEPT: &[(&str, &str)] = &[
    (
        "crates/canoa-host/src/words/es.rs",
        "its keys are the English descriptions the providers write, which are doc comments, and its values their Spanish",
    ),
    (
        "crates/canoa-host/src/words.rs",
        "it names the words of the default brand that the texts are written with, which `localize` says as the build's own",
    ),
];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !matches!(name.as_str(), "target" | "tests" | "examples" | "benches") {
                sources(&path, found);
            }
        } else if name.ends_with(".rs")
            && !matches!(name.as_str(), "tests.rs" | "testkit.rs")
            && !name.ends_with("_tests.rs")
        {
            found.push(path);
        }
    }
}

/// The lines of `text` that hold a string naming the default configuration file, outside comments and the test module at the end.
fn named(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let code = line.trim_start();
        let test_module = code.starts_with("#[cfg(test)]")
            && lines
                .get(at + 1)
                .is_some_and(|next| next.trim_start().starts_with("mod "));
        if test_module {
            break;
        }
        if code.starts_with("//") || !code.contains('"') {
            continue;
        }
        if code.to_lowercase().contains(DEFAULT_FILE) && !code.contains("CONFIG_FILE") {
            found.push((at + 1, code.to_owned()));
        }
    }
    found
}

#[test]
fn what_counts_as_a_string_that_names_the_default_file() {
    assert_eq!(named("let a = \"add it to canoa.cfg\";").len(), 1);
    assert_eq!(named("let a = \"add it to Canoa.cfg\";").len(), 1);
    assert!(named("// the canoa.cfg file is read").is_empty());
    assert!(named("let a = format!(\"add it to {CONFIG_FILE}\");").is_empty());
    assert!(named("text.replace(\"canoa.cfg\", CONFIG_FILE)").is_empty());
    assert!(named("fn f() {}\n#[cfg(test)]\nmod tests {\n let a = \"canoa.cfg\";\n}").is_empty());
}

#[test]
fn no_string_of_a_program_spells_the_default_configuration_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for folder in ["crates", "extensions"] {
        let Ok(members) = std::fs::read_dir(root.join(folder)) else {
            continue;
        };
        for member in members.flatten() {
            sources(&member.path().join("src"), &mut files);
        }
    }
    let mut problems = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        if KEPT.iter().any(|(kept, _)| *kept == relative) {
            continue;
        }
        let text =
            String::from_utf8_lossy(&std::fs::read(&file).expect("a source file")).into_owned();
        for (at, line) in named(&text) {
            problems.push(format!("{relative}:{at}: {line}"));
        }
    }
    assert!(
        problems.is_empty(),
        "name the file with canoa::brand::CONFIG_FILE:\n{}",
        problems.join("\n")
    );
}
