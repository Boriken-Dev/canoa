//! The folders an agent keeps a login in on this computer besides its usual one: each harness entry's `login_dir`, and each folder
//! beside the agent's own in the person's home whose name starts with it (`.agent-work` beside `.agent`) and holds the file the
//! agent keeps its login in. What the agent's description names (its folder, the variable that moves it, the login's file) is the
//! only thing read; nothing here names an agent.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "folders are std's"
)]

use std::path::{Path, PathBuf};

use crate::config::{Config, EntryKind};

/// The most folders looked at in the folder that holds an agent's own, so a home with very many does not hold up a listing.
const MAX_LOOKED_AT: usize = 4096;

/// One login folder.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct LoginFolder {
    /// The harness whose login it holds.
    pub(crate) agent: String,
    /// The folder, as canoa.cfg names it or as it was found.
    pub(crate) folder: PathBuf,
    /// The harness entry of canoa.cfg whose `login_dir` it is; `None` for a folder canoa.cfg does not name.
    pub(crate) entry: Option<String>,
}

/// Every login folder: canoa.cfg's first, in the order of its entries, then those found beside each agent's own, by name.
pub(crate) fn all(config: &Config, catalogs: &super::matching::Catalogs<'_>) -> Vec<LoginFolder> {
    let mut found: Vec<LoginFolder> = config
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::Harness {
                harness, options, ..
            } => options.login_dir.as_ref().map(|folder| LoginFolder {
                agent: harness.clone(),
                folder: folder.clone(),
                entry: Some(entry.name.clone()),
            }),
            _ => None,
        })
        .collect();
    let Some(home) = crate::user_home() else {
        return found;
    };
    for harness in catalogs.harnesses() {
        let Some(vendor) = crate::vendors::by_agent(&harness) else {
            continue;
        };
        let (Some(_), Some(own)) = (vendor.home_variable, vendor.home_folder) else {
            continue;
        };
        let Some(file) = login_file(catalogs, &harness) else {
            continue;
        };
        let own = crate::vendors::below(&home, own);
        let named: Vec<PathBuf> = found
            .iter()
            .filter(|each| each.agent == harness)
            .map(|each| same(&each.folder))
            .collect();
        for folder in beside(&own, &file) {
            if !named.contains(&same(&folder)) {
                found.push(LoginFolder {
                    agent: harness.clone(),
                    folder,
                    entry: None,
                });
            }
        }
    }
    found
}

/// The name of the file `harness` keeps its login in, as its description says for the first of its kinds that has one.
fn login_file(catalogs: &super::matching::Catalogs<'_>, harness: &str) -> Option<String> {
    let catalog = catalogs.of(harness)?;
    catalog.kinds.iter().find_map(|kind| {
        crate::vendors::behave(harness, |vendor| vendor.login_file(kind.id.clone()))
            .and_then(Result::ok)
            .flatten()
            .map(|login| login.file)
    })
}

/// The folders beside `own` whose name is `own`'s with more after it and that hold `file`, by name; not `own` itself.
fn beside(own: &Path, file: &str) -> Vec<PathBuf> {
    let (Some(parent), Some(name)) = (own.parent(), own.file_name().and_then(|name| name.to_str()))
    else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = read
        .take(MAX_LOOKED_AT)
        .filter_map(Result::ok)
        .filter(|each| {
            each.file_name()
                .to_str()
                .is_some_and(|each| each.len() > name.len() && each.starts_with(name))
        })
        .map(|each| each.path())
        .filter(|folder| folder.is_dir() && folder.join(file).is_file())
        .collect();
    found.sort();
    found
}

/// `folder` as the file system names it, so two ways of writing one folder compare equal.
fn same(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// What a usage report says is left, in thousandths: what the most used of its windows leaves; `None` when it gives no window
/// with a limit.
pub(crate) fn left_permille(report: &coqui_acp_api::UsageReport) -> Option<u16> {
    report
        .buckets
        .iter()
        .filter_map(coqui_acp_api::UsageReport::fraction_permille)
        .max()
        .map(|used| 1000_u16.saturating_sub(used.min(1000)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_beside_the_agents_own_is_found_when_it_holds_the_login_file() {
        let root = crate::test_isolation::temp_dir()
            .join(format!("canoa-login-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (folder, login) in [
            (".agent", true),
            (".agent-ana", true),
            (".agent-person", false),
            (".agentx", true),
            (".other", true),
        ] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            if login {
                std::fs::write(dir.join("login.json"), "{}").unwrap();
            }
        }
        std::fs::write(root.join(".agent-file"), "").unwrap();
        let found = beside(&root.join(".agent"), "login.json");
        assert_eq!(found, [root.join(".agent-ana"), root.join(".agentx")]);
        assert!(beside(&root.join(".none"), "login.json").is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_is_left_is_what_the_most_used_window_leaves() {
        use coqui_acp_api::usage::Bucket;
        let mut report = coqui_acp_api::UsageReport::new();
        assert_eq!(left_permille(&report), None);
        let bucket = |used: u64| {
            let mut bucket = Bucket::new("window");
            bucket.limit = Some(100);
            bucket.used = Some(used);
            bucket
        };
        report.buckets = vec![bucket(30), bucket(75)];
        assert_eq!(left_permille(&report), Some(250));
    }
}
