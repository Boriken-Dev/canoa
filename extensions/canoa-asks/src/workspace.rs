//! The workspace of a session: its folder, written one way, so two spellings of one folder are one place and two folders (two worktrees
//! of one repository included) are two.

use std::path::Path;

/// The key of the workspace `folder` names: the folder as the system spells it, with `/` between its parts, no closing `/` and, where
/// the system does not tell `A` from `a`, in lower case. A folder that cannot be found is kept as written.
#[must_use]
pub fn key(folder: &str) -> String {
    let named = Path::new(folder);
    let found = std::fs::canonicalize(named).unwrap_or_else(|_| named.to_path_buf());
    let mut text = found.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/") {
        // A drive spelled the verbatim way (`//?/C:/x`) is the drive.
        text = rest.to_owned();
    }
    while text.len() > 1 && text.ends_with('/') && !text.ends_with(":/") {
        text.pop();
    }
    if cfg!(windows) {
        text = text.to_lowercase();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_has_one_spelling_and_two_folders_are_two_places() {
        let base = std::env::temp_dir().join(format!("canoa-asks-ws-{}", std::process::id()));
        let (one, two) = (base.join("one"), base.join("two"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        let named = one.to_string_lossy().into_owned();
        assert_eq!(key(&named), key(&format!("{named}/")));
        assert_eq!(key(&named), key(&format!("{named}/.")));
        assert_eq!(key(&named), key(&named.replace('\\', "/")));
        assert_ne!(key(&named), key(&two.to_string_lossy()));
        assert!(!key(&named).ends_with('/'));
        assert!(!key(&named).contains('\\'));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_folder_that_is_not_there_is_kept_as_written() {
        let key = key("/no/such/folder/");
        assert!(key.ends_with("no/such/folder"));
    }
}
