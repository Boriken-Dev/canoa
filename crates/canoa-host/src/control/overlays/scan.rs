//! `skill/scan`: which skills a source holds, found the way `npx skills` finds them and listed from their `SKILL.md` front
//! matter alone. The tree is listed and each `SKILL.md` read through the content registry, so a scheme a library adds is scanned
//! as a git repository is; no skill's other file is read and nothing is installed or kept.

use coqui_aos::{
    Case, EXCLUDED_COMPONENTS, Format, Settings, read_front_matter, valid_relative_path,
};
use serde_json::Value;

use super::reach::{LINK, SUBMODULE};
use super::rows::{Scanned, ScannedSkill, SkillSourceParams};
use super::tree::below;
use super::{Done, Overlays, Trust, valid_skill_name};
use crate::content::Content;

/// The most entries a source's tree may list before a scan stops: a source this large names the folder to read.
const MAX_ENTRIES: usize = 262_144;
/// The most skills one scan lists.
const MAX_SKILLS: usize = 1024;
/// The most bytes of a `SKILL.md` a scan reads for its front matter.
const MAX_SKILL_MD: u64 = 256 * 1024;
/// The most characters of a description a scan carries.
const MAX_DESCRIPTION: usize = 1024;
/// How deep below the folder scanned a `SKILL.md` is looked for when none is in the usual places.
const MAX_DEPTH: usize = 5;

/// The folders whose subfolders are skills that no agent of this host owns, which `npx skills` reads first and other agents read from:
/// a data file, one folder a line.
const COMMON_FOLDERS: &str = include_str!("skill_folders.txt");

/// The folders whose subfolders are skills: `custom` when set (from `[host.store] skill_folders`), else [`COMMON_FOLDERS`],
/// plus the folder each loaded agent says it reads skills from.
fn skill_folders(custom: Option<&[String]>) -> Vec<String> {
    let mut folders: Vec<String> = match custom {
        Some(configured) => configured
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect(),
        None => COMMON_FOLDERS
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect(),
    };
    for folder in crate::vendors::all()
        .into_iter()
        .filter_map(|vendor| vendor.skills_folder)
    {
        if !folders.iter().any(|held| held == folder) {
            folders.push(folder.to_owned());
        }
    }
    folders
}

/// One `SKILL.md` the tree holds: its folder below the folder scanned (empty for that folder itself) and its size.
struct Found {
    folder: String,
    size: u64,
}

impl Overlays {
    /// `skill/scan` `{"repo", "ref"?, "path"?, "own"?}` -> `{"commit", "skills": [{name, description, path, problem?}], "skipped",
    /// "truncated"}`: the skills the source holds at one commit. `path` is the folder of the source to read, the whole of it when
    /// empty; each skill's `path` is from the source's root, as `skill/fetch` takes it. A skill whose name is no skill name or
    /// is not its folder's carries a `problem` and is not to be installed. `skipped` counts what was left out: a `SKILL.md`
    /// that is no skill (no front matter naming it and saying what it does), one marked internal, and a second of a name. The
    /// source is read through `content`.
    pub(crate) fn skill_scan_in(
        &self,
        content: &Content,
        asked: &SkillSourceParams,
        local: &dyn Fn(&str) -> bool,
    ) -> Done<Scanned> {
        let named = Self::skill_source(asked, local)?;
        let person = named.trust == Trust::Own;
        // The head is fixed once, so every `SKILL.md` is read at the revision the listing came from.
        let (place, revision) = super::tree::fixed(content, person, &named.uri)?;
        let listed = Self::list_tree(content, person, &place, MAX_ENTRIES)
            .map_err(|(code, why)| (code, format!("{why}: name a folder of it")))?;
        let found = choose_from(listed, self.skill_folders.as_deref());
        let (skills, skipped, truncated) =
            self.read_skills(content, person, &place, &named.path, found)?;
        Ok(Scanned {
            commit: revision,
            skills,
            skipped,
            truncated,
        })
    }

    /// The listing of each `SKILL.md` in `found`, read at `place`: its front matter alone.
    fn read_skills(
        &self,
        content: &Content,
        person: bool,
        place: &str,
        path: &str,
        found: Vec<Found>,
    ) -> Result<(Vec<ScannedSkill>, usize, bool), (i32, String)> {
        let truncated = found.len() > MAX_SKILLS;
        let readable: Vec<&Found> = found
            .iter()
            .filter(|each| each.size <= MAX_SKILL_MD)
            .take(MAX_SKILLS)
            .collect();
        let mut skipped = found.len().min(MAX_SKILLS) - readable.len();
        let mut listed: Vec<(bool, String, ScannedSkill)> = Vec::new();
        for each in readable {
            let file = if each.folder.is_empty() {
                "SKILL.md".to_owned()
            } else {
                format!("{}/SKILL.md", each.folder)
            };
            let bytes = content
                .open_bytes(&below(place, &file)?, person, MAX_SKILL_MD)
                .map_err(|why| super::tree::failure(&why))?;
            let Some(Said {
                name,
                description,
                internal,
            }) = front_matter_of(&bytes)
            else {
                skipped += 1;
                continue;
            };
            if internal {
                skipped += 1;
                continue;
            }
            let full = match (path.is_empty(), each.folder.is_empty()) {
                (_, true) => path.to_owned(),
                (true, false) => each.folder.clone(),
                (false, false) => format!("{path}/{}", each.folder),
            };
            // The folder is what a skill's name has to be, as the Agent Skills specification says; a skill at the root has none.
            let folder = full.rsplit('/').next().unwrap_or_default();
            let problem = if !(valid_skill_name(&name) && valid_relative_path(&name)) {
                Some("its name is not one a skill may have".to_owned())
            } else if !folder.is_empty() && folder != name {
                Some(format!(
                    "its name is {name}, and the name has to be its folder's, {folder}"
                ))
            } else {
                None
            };
            let sound = problem.is_none();
            let entry = ScannedSkill {
                name: name.clone(),
                description,
                path: full,
                problem,
            };
            listed.push((sound, name, entry));
        }
        // Two skills of a name: the one a person can install keeps it, and else the first folder.
        listed.sort_by_key(|(sound, ..)| !sound);
        let mut kept: Vec<(String, ScannedSkill)> = Vec::new();
        for (_, name, entry) in listed {
            if kept.iter().any(|(each, _)| *each == name) {
                skipped += 1;
            } else {
                kept.push((name, entry));
            }
        }
        kept.sort_by_key(|(name, _)| name.to_lowercase());
        Ok((
            kept.into_iter().map(|(_, entry)| entry).collect(),
            skipped,
            truncated,
        ))
    }
}

/// The `SKILL.md`s `listed` holds, chosen as `npx skills` chooses: a link is no file, and nothing under an excluded name counts.
fn choose_from(
    listed: Vec<canoa::content::ListEntry>,
    custom_folders: Option<&[String]>,
) -> Vec<Found> {
    let mut found: Vec<Found> = listed
        .into_iter()
        .filter_map(|entry| {
            let (folder, name) = entry.path.rsplit_once('/').unwrap_or(("", &entry.path));
            let stat = entry.stat.as_ref();
            let media = stat.and_then(|stat| stat.content_type.as_deref());
            if name != "SKILL.md"
                || matches!(media, Some(LINK | SUBMODULE))
                || folder
                    .split('/')
                    .any(|part| EXCLUDED_COMPONENTS.contains(&part))
            {
                return None;
            }
            Some(Found {
                folder: folder.to_owned(),
                size: stat.and_then(|stat| stat.size).unwrap_or(0),
            })
        })
        .collect();
    found.sort_by(|a, b| a.folder.cmp(&b.folder));
    choose(found, custom_folders)
}

/// The `SKILL.md`s `npx skills` lists of `found`, in folder order: the folder's own alone when it has one, else those directly
/// inside the usual folders, else any within [`MAX_DEPTH`] folders.
fn choose(found: Vec<Found>, custom_folders: Option<&[String]>) -> Vec<Found> {
    if found.iter().any(|each| each.folder.is_empty()) {
        return found
            .into_iter()
            .filter(|each| each.folder.is_empty())
            .collect();
    }
    // A skill directly inside `skills/` has the folder `skills/<name>`, whose parent is a usual folder.
    let folders = skill_folders(custom_folders);
    let usual = |each: &Found| {
        each.folder
            .rsplit_once('/')
            .is_some_and(|(parent, _)| folders.iter().any(|held| held == parent))
    };
    if found.iter().any(usual) {
        return found.into_iter().filter(usual).collect();
    }
    found
        .into_iter()
        .filter(|each| each.folder.split('/').count() <= MAX_DEPTH)
        .collect()
}

/// What a `SKILL.md`'s front matter says of the skill.
struct Said {
    name: String,
    description: String,
    /// `metadata.internal` is true: the skill is its source's own, not offered.
    internal: bool,
}

/// What `bytes` say of a skill, or none when its front matter is not YAML naming it and saying what it does.
fn front_matter_of(bytes: &[u8]) -> Option<Said> {
    let read = read_front_matter(bytes, &Settings::default());
    if read.error.is_some() || read.case != Case::Mapping || read.format != Some(Format::Yaml) {
        return None;
    }
    let data = read.data?;
    let name = data.get("name")?.as_str()?.to_owned();
    let description: String = data
        .get("description")?
        .as_str()?
        .chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .take(MAX_DESCRIPTION)
        .collect();
    if name.is_empty() || name.len() > 256 || description.trim().is_empty() {
        return None;
    }
    let internal = data
        .get("metadata")
        .and_then(Value::as_object)
        .and_then(|metadata| metadata.get("internal"))
        .is_some_and(|internal| internal == &Value::Bool(true));
    Some(Said {
        name,
        description,
        internal,
    })
}
