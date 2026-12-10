//! Finds the sign-in plugin libraries cargo builds for this crate's tests.

use std::path::PathBuf;

/// The library cargo built for the dev-dependency `name`. Cargo before 1.100 leaves it in the profile's `deps/`; 1.100 keeps it in
/// a folder of its package under `build/`. The profile folder is the first ancestor of the test binary with an `examples/` folder.
pub(super) fn plugin(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary's path");
    let profile = exe
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .unwrap_or_else(|| panic!("no folder with examples/ above {}", exe.display()));
    let prefix = format!("lib{name}_plugin");
    let mut found = Vec::new();
    let mut folders = vec![profile.join("deps"), profile.join("build")];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let file = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                folders.push(entry.path());
            } else if file.starts_with(&prefix) && file.ends_with(std::env::consts::DLL_SUFFIX) {
                found.push(entry);
            }
        }
    }
    found
        .into_iter()
        .max_by_key(|file| file.metadata().and_then(|meta| meta.modified()).ok())
        .map(|file| file.path())
        .unwrap_or_else(|| panic!("{name}'s plugin is built under {}", profile.display()))
}
