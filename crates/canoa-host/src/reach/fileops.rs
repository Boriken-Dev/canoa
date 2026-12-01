//! The file calls of a reach, over an environment's directories: a path is split into the folder that holds it and its last name,
//! the folder is opened through the environment (which keeps a `confined` source inside its root), and the call is the folder's.
//! A failure keeps the word the environment gave it.

use agentic_host::Directory;
use agentic_host::model::{DirEntryModel, FileStat, OpenModel, TimeModel};
use agentic_host::path::{Rules, Syntax};
use agentic_host::vocab;
use canoa::environment::files::{self, WriteOptions, word};
use canoa::reach::{Listing, WriteModel};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_env::Env;

use super::Placed;

/// How many entries one read of a folder asks for.
const PAGE: u64 = 256;

fn invalid(message: &str) -> ProviderError {
    files::failure(word::INVALID, message)
}

fn absolute(path: &str, syntax: Syntax) -> bool {
    match syntax {
        Syntax::Windows => {
            let bytes = path.as_bytes();
            path.starts_with(['/', '\\'])
                || (bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && (bytes[2] == b'/' || bytes[2] == b'\\'))
        }
        _ => path.starts_with('/'),
    }
}

/// `path` made absolute: as written, or below the place's working folder when it says one.
fn full(placed: &Placed, rules: &Rules, path: &str) -> Result<String, ProviderError> {
    if path.is_empty() || path.contains('\0') {
        return Err(invalid("a path is not empty and has no NUL"));
    }
    if absolute(path, rules.syntax) {
        return Ok(path.to_owned());
    }
    let cwd = placed.info.cwd.as_deref().ok_or_else(|| {
        invalid(&format!(
            "a path is absolute: environment {} does not say its working folder",
            placed.name
        ))
    })?;
    let separator = if rules.syntax == Syntax::Windows {
        '\\'
    } else {
        '/'
    };
    Ok(format!(
        "{}{separator}{path}",
        cwd.trim_end_matches(['/', '\\'])
    ))
}

/// The folder that holds `path` and its name there; for a path that is a root, the folder itself and `.`.
fn locate(placed: &Placed, path: &str) -> Result<(Object<dyn Directory>, String), ProviderError> {
    let rules = Env::rules(&placed.info);
    let path = full(placed, &rules, path)?;
    match rules.split(&path) {
        Some((parent, name)) => Ok((placed.env.provider().open_dir(&parent)?, name)),
        None => Ok((placed.env.provider().open_dir(&path)?, ".".to_owned())),
    }
}

/// The folder `parent` and `name` in it; with `climb`, when the folder is not there yet, the nearest one above it that is and the
/// path from it, so what is made there makes the folders between.
fn below(
    placed: &Placed,
    rules: &Rules,
    parent: String,
    name: String,
    climb: bool,
) -> Result<(Object<dyn Directory>, String), ProviderError> {
    let (mut dir_path, mut rest) = (parent, name);
    loop {
        match placed.env.provider().open_dir(&dir_path) {
            Ok(dir) => return Ok((dir, rest)),
            Err(error) if climb && files::failure_kind(&error) == Some(word::NOT_FOUND) => {
                let Some((above, last)) = rules.split(&dir_path) else {
                    return Err(error);
                };
                rest = format!("{last}/{rest}");
                dir_path = above;
            }
            Err(error) => return Err(error),
        }
    }
}

pub(super) fn stat(placed: &Placed, path: &str, follow: bool) -> Result<FileStat, ProviderError> {
    let (dir, name) = locate(placed, path)?;
    dir.stat(&name, follow)
}

pub(super) fn list(
    placed: &Placed,
    path: &str,
    after: &str,
    max: u32,
    host_max: u32,
) -> Result<Listing, ProviderError> {
    let rules = Env::rules(&placed.info);
    let at = full(placed, &rules, path)?;
    let dir = placed.env.provider().open_dir(&at)?;
    let reader = dir.read_dir(".")?;
    let mut entries: Vec<DirEntryModel> = Vec::new();
    loop {
        let next = reader.next(PAGE)?;
        if next.is_empty() {
            break;
        }
        entries.extend(next);
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    if !after.is_empty() {
        entries.retain(|entry| entry.name.as_str() > after);
    }
    let page = match (max, host_max) {
        (0, 0) => usize::MAX,
        (0, limit) | (limit, 0) => limit as usize,
        (asked, limit) => asked.min(limit) as usize,
    };
    if entries.len() <= page {
        return Ok(Listing::new(entries, None));
    }
    entries.truncate(page);
    let next = entries.last().map(|entry| entry.name.clone());
    Ok(Listing::new(entries, next))
}

pub(super) fn read(placed: &Placed, path: &str, limit: u64) -> Result<Vec<u8>, ProviderError> {
    let (dir, name) = locate(placed, path)?;
    files::read_to_end(&*dir, &name, if limit == 0 { u64::MAX } else { limit })
}

pub(super) fn write(
    placed: &Placed,
    path: &str,
    data: &[u8],
    options: &WriteModel,
) -> Result<(), ProviderError> {
    let rules = Env::rules(&placed.info);
    let path = full(placed, &rules, path)?;
    let (parent, name) = rules
        .split(&path)
        .ok_or_else(|| invalid("a path to write names a file, not a root"))?;
    let write_options = WriteOptions::default()
        .atomic(options.atomic)
        .parents(options.parents);
    let (dir, rest) = below(placed, &rules, parent, name, options.parents)?;
    files::write_replacing(&*dir, &rest, data, write_options)?;
    if let Some(mode) = options.mode {
        dir.set_mode(&rest, mode)?;
    }
    Ok(())
}

pub(super) fn open(
    placed: &Placed,
    path: &str,
    options: OpenModel,
) -> Result<Object<dyn agentic_host::File>, ProviderError> {
    let (dir, name) = locate(placed, path)?;
    dir.open_file(&name, options)
}

pub(super) fn create_dir(
    placed: &Placed,
    path: &str,
    parents: bool,
    mode: Option<u32>,
) -> Result<(), ProviderError> {
    let rules = Env::rules(&placed.info);
    let path = full(placed, &rules, path)?;
    let Some((parent, name)) = rules.split(&path) else {
        return Err(files::failure(word::EXISTS, "a root is there already"));
    };
    let (dir, rest) = below(placed, &rules, parent, name, parents)?;
    dir.create_dir(&rest, mode, parents)
}

pub(super) fn remove(placed: &Placed, path: &str, recursive: bool) -> Result<(), ProviderError> {
    let (dir, name) = locate(placed, path)?;
    let is_dir = dir
        .stat(&name, false)
        .is_ok_and(|stat| stat.kind == vocab::file_kind::DIR);
    match (is_dir, recursive) {
        (true, true) => dir.remove_dir_all(&name),
        (true, false) => dir.remove_dir(&name),
        (false, _) => dir.remove_file(&name),
    }
}

/// The ancestors of the absolute `path` (itself first) with the names that lead from each down to it.
fn climb(rules: &Rules, path: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut current = path.to_owned();
    loop {
        out.push((current.clone(), names.clone()));
        match rules.split(&current) {
            Some((parent, name)) => {
                names.insert(0, name);
                current = parent;
            }
            None => return out,
        }
    }
}

fn same(rules: &Rules, left: &str, right: &str) -> bool {
    let trim = |text: &str| text.trim_end_matches(['/', '\\']).to_owned();
    let (left, right) = (trim(left), trim(right));
    if rules.fold_case {
        left.eq_ignore_ascii_case(&right)
    } else {
        left == right
    }
}

pub(super) fn rename(
    placed: &Placed,
    from: &str,
    to: &str,
    overwrite: bool,
) -> Result<(), ProviderError> {
    let rules = Env::rules(&placed.info);
    let from = full(placed, &rules, from)?;
    let to = full(placed, &rules, to)?;
    let (Some((from_parent, from_name)), Some((to_parent, to_name))) =
        (rules.split(&from), rules.split(&to))
    else {
        return Err(invalid("a rename names files, not roots"));
    };
    // Both names are relative to the nearest folder above the two.
    let above = climb(&rules, &from_parent);
    let below = climb(&rules, &to_parent);
    for (ancestor, from_names) in &above {
        let Some((_, to_names)) = below
            .iter()
            .find(|(candidate, _)| same(&rules, candidate, ancestor))
        else {
            continue;
        };
        let join = |names: &[String], last: &str| {
            names
                .iter()
                .map(String::as_str)
                .chain(core::iter::once(last))
                .collect::<Vec<_>>()
                .join("/")
        };
        let dir = placed.env.provider().open_dir(ancestor)?;
        return dir.rename(
            &join(from_names, &from_name),
            &join(to_names, &to_name),
            overwrite,
        );
    }
    Err(files::failure(
        word::CROSSES_DEVICES,
        "the two names have no folder above them in common",
    ))
}

pub(super) fn read_link(placed: &Placed, path: &str) -> Result<String, ProviderError> {
    let (dir, name) = locate(placed, path)?;
    dir.read_link(&name)
}

pub(super) fn symlink(
    placed: &Placed,
    target: &str,
    link: &str,
    to_directory: bool,
) -> Result<(), ProviderError> {
    let (dir, name) = locate(placed, link)?;
    dir.symlink(target, &name, to_directory)
}

pub(super) fn set_times(
    placed: &Placed,
    path: &str,
    accessed: Option<TimeModel>,
    modified: Option<TimeModel>,
) -> Result<(), ProviderError> {
    let (dir, name) = locate(placed, path)?;
    dir.set_times(&name, accessed, modified)
}

pub(super) fn set_mode(placed: &Placed, path: &str, mode: u32) -> Result<(), ProviderError> {
    let (dir, name) = locate(placed, path)?;
    dir.set_mode(&name, mode)
}
