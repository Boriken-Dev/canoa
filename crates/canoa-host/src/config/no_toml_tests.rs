//! canoa.cfg is read as a guatiao value, by guatiao-serde's codecs, and never through the `toml` crate: only what edits the file in
//! place (`cfg_edit.rs`), the web page's index and the extension catalog name that crate's types.

use std::path::{Path, PathBuf};

const EDITS_TOML: [&str; 3] = ["cfg_edit.rs", "web/index.rs", "store/extension_catalog.rs"];

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("a source folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

fn is_test_file(relative: &str) -> bool {
    relative
        .rsplit('/')
        .next()
        .is_some_and(|name| name == "tests.rs" || name.ends_with("_tests.rs"))
        || relative.split('/').any(|part| part == "tests")
}

#[test]
fn canoa_cfg_names_toml_only_where_it_edits_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    assert!(files.len() > 100, "the sources were found");
    let mut named = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .expect("under src")
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_file(&relative) || EDITS_TOML.contains(&relative.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("a source file");
        // A test module written inline is test code, and so is what follows it.
        let mut code = String::new();
        let mut lines = text.lines().peekable();
        while let Some(line) = lines.next() {
            if line.trim() == "#[cfg(test)]"
                && lines
                    .peek()
                    .is_some_and(|next| next.starts_with("mod ") && next.ends_with('{'))
            {
                break;
            }
            code.push_str(line);
            code.push('\n');
        }
        // guatiao-serde's own reader is `text::toml`, the codec this test stands for.
        let code = code.replace("text::toml::", "");
        if code.contains("toml::") {
            named.push(relative);
        }
    }
    assert!(
        named.is_empty(),
        "these files name the toml crate and are not where canoa.cfg is edited: {named:?}"
    );
}
