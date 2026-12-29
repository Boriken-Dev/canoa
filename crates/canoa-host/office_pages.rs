//! Stages the branded Office pages for embedding, using the same rules as the static site.

use alloc::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::names::Names;

/// Embeds the copies of the task pane's pages that carry the build's brand.
pub fn build() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let default = root.join("crates/canoa/brand/brand.json");
    println!("cargo:rerun-if-env-changed=BRAND_FILE");
    let selected = std::env::var_os("BRAND_FILE")
        .filter(|path| !path.is_empty())
        .map_or_else(|| default.clone(), PathBuf::from);
    let written = read_names(&default);
    let brand = read_names(&selected);
    let rules: BTreeMap<String, Vec<(String, String, String)>> =
        serde_json::from_str(&read(&root.join("app/tool/branded.json")))
            .expect("the page branding rules are readable");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it"));
    for (path, rules) in rules {
        let Some(file) = path.strip_prefix("office/taskpane/") else {
            continue;
        };
        let source = read(&root.join("clients").join(&path));
        let mut edits = Vec::new();
        for (kind, pattern, key) in rules {
            let value = |names: &Names| {
                let value = match key.as_str() {
                    "name" => &names.name,
                    "program" => &names.program,
                    "config_file" => &names.config_file,
                    _ => panic!("{path}: unknown brand key {key}"),
                };
                match kind.as_str() {
                    // Brand names reject HTML delimiters and quotes.
                    "html" => value.clone(),
                    "js" => value.replace('\'', "\\u0027"),
                    _ => panic!("{path}: unknown page format {kind}"),
                }
            };
            let old = pattern.replace("{}", &value(&written));
            let new = pattern.replace("{}", &value(&brand));
            let mut matches = source.match_indices(&old).peekable();
            assert!(
                matches.peek().is_some(),
                "{path} does not hold {old:?}, which the brand's {key} replaces"
            );
            if old != new {
                edits.extend(matches.map(|(offset, matched)| (offset, matched.len(), new.clone())));
            }
        }
        edits.sort_unstable_by_key(|&(offset, _, _)| offset);
        let mut end = 0;
        let mut body = String::with_capacity(source.len());
        for (offset, length, replacement) in edits {
            assert!(offset >= end, "{path}: overlapping branding rules");
            body.push_str(&source[end..offset]);
            body.push_str(&replacement);
            end = offset + length;
        }
        body.push_str(&source[end..]);
        std::fs::write(out.join(file), body).expect("writes the branded Office page");
    }
}

fn read(path: &Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn read_names(path: &Path) -> Names {
    Names::read(&read(path)).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
