//! `canoa container-entry`: the first process of a person's container. A container has no account of the person's, so this makes
//! the one the host runs as: it writes the name service files the image links to (`passwd`, `group`, and `sudoers` when the person
//! has `sudo`), makes the folder of the host's sockets, sets the person's environment and runs the program after `--` as them.
//!
//! The person's rights inside are one of two:
//! - root alias: the person's name on user id 0. There is no `sudo` and no setuid program; what makes it safe is that the container's
//!   user namespace maps inside root to an unprivileged id outside.
//! - `sudo`: an ordinary user, id 1000, who may run anything through `sudo` with no password. The program runs as that user.

use std::io;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

/// The inside id of a person with `sudo`. Every person's is the same: each container has a namespace of its own.
pub const SUDO_UID: u32 = 1000;

/// What the person's identity has inside the container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Rights {
    /// The person's name on user id 0, with no `sudo`.
    RootAlias,
    /// An ordinary user with `sudo` and no password.
    Sudo,
}

impl core::str::FromStr for Rights {
    type Err = String;

    fn from_str(words: &str) -> Result<Self, String> {
        match words {
            "root-alias" | "root_alias" => Ok(Self::RootAlias),
            "sudo" => Ok(Self::Sudo),
            other => Err(format!("rights: `{other}` is not root-alias or sudo")),
        }
    }
}

/// Whether `name` can be the person's: letters, digits, `_`, `.` and `-`, not starting with a digit or a dash, at most 32
/// characters. It goes into `passwd`, a path and an environment variable, so nothing else is let through.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && name.len() <= 32
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// What to write and set for one person.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Plan {
    /// The person's name.
    pub name: String,
    /// The user id and group id the program runs as inside.
    pub id: u32,
    /// The text of `passwd`.
    pub passwd: String,
    /// The text of `group`.
    pub group: String,
    /// The text of `sudoers`, for a person with `sudo`.
    pub sudoers: Option<String>,
    /// The person's home: `HOME`.
    pub home: PathBuf,
    /// The variables set for the program.
    pub environment: Vec<(&'static str, String)>,
}

/// The files and environment of `name` with `rights`, whose home is under `home_root`.
///
/// # Errors
///
/// When `name` is not one a person can have.
pub fn plan(name: &str, rights: Rights, home_root: &Path) -> Result<Plan, String> {
    if !valid_name(name) {
        return Err(format!(
            "the person's name `{name}` is not letters, digits, `_`, `.` and `-`, starting with a letter or `_`"
        ));
    }
    let id = match rights {
        Rights::RootAlias => 0,
        Rights::Sudo => SUDO_UID,
    };
    let home = home_root.join(name);
    let shell = "/bin/sh";
    let mut passwd = format!("{name}:x:{id}:{id}:{name}:{}:{shell}\n", home.display());
    let mut group = format!("{name}:x:{id}:\n");
    // The person is listed first, so that the name for their id is theirs; the lines a system has stay for what looks them up.
    for (line, entry) in [
        ("root:x:0:0:root:/root:/bin/sh\n", "root"),
        (
            "nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin\n",
            "nobody",
        ),
    ] {
        if entry != name {
            passwd.push_str(line);
        }
    }
    for (line, entry) in [("root:x:0:\n", "root"), ("nogroup:x:65534:\n", "nogroup")] {
        if entry != name {
            group.push_str(line);
        }
    }
    let sudoers = (rights == Rights::Sudo).then(|| format!("{name} ALL=(ALL) NOPASSWD:ALL\n"));
    let environment = vec![
        ("USER", name.to_owned()),
        ("LOGNAME", name.to_owned()),
        ("HOME", home.to_string_lossy().into_owned()),
        ("HOSTNAME", name.to_owned()),
        ("SHELL", shell.to_owned()),
    ];
    Ok(Plan {
        name: name.to_owned(),
        id,
        passwd,
        group,
        sudoers,
        home,
        environment,
    })
}

fn write_file(path: &Path, text: &str, mode: u32) -> io::Result<()> {
    use std::io::Write as _;
    // A file the image links the name service to is replaced, not written through, so that a link left in `etc_dir` goes nowhere.
    let _ = std::fs::remove_file(path);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

fn make_dir(path: &Path) -> io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(path)
}

/// Writes `plan`'s files into `etc_dir`, makes the folder of the host's sockets, `run_dir/NAME`, and the person's home when the
/// image has none, and gives each folder it made to the person. What was there before is not changed.
///
/// # Errors
///
/// When a file or folder cannot be made.
pub fn apply(plan: &Plan, etc_dir: &Path, run_dir: &Path) -> io::Result<()> {
    make_dir(etc_dir)?;
    write_file(&etc_dir.join("passwd"), &plan.passwd, 0o644)?;
    write_file(&etc_dir.join("group"), &plan.group, 0o644)?;
    if let Some(sudoers) = &plan.sudoers {
        write_file(&etc_dir.join("sudoers"), sudoers, 0o440)?;
    }
    for folder in [run_dir.join(&plan.name), plan.home.clone()] {
        let existed = folder.exists();
        make_dir(&folder)?;
        if !existed && rustix::process::geteuid().as_raw() == 0 && plan.id != 0 {
            std::os::unix::fs::chown(&folder, Some(plan.id), Some(plan.id))?;
        }
        if !existed {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

/// Runs `program` with `args` as the person `plan` describes, in place of this process: with the person's environment, and as the
/// person's id when this process is root and the person is not. Does not return when it runs.
///
/// # Errors
///
/// When this process is neither root nor the person's id, or the program cannot be run.
pub fn exec(plan: &Plan, program: &std::ffi::OsStr, args: &[std::ffi::OsString]) -> io::Error {
    use std::os::unix::process::CommandExt as _;
    let own = rustix::process::geteuid().as_raw();
    let mut command = std::process::Command::new(program);
    command.args(args);
    for (name, value) in &plan.environment {
        command.env(name, value);
    }
    if own != plan.id {
        if own != 0 {
            return io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "container-entry runs as user id {own}: the person's is {}, so it can only be started as root or as them",
                    plan.id
                ),
            );
        }
        command.uid(plan.id).gid(plan.id);
    }
    command.exec()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Rights, SUDO_UID, apply, plan, valid_name};

    fn lines(text: &str) -> Vec<&str> {
        text.lines().collect()
    }

    #[test]
    fn a_name_is_the_persons_only_when_it_is_safe_in_passwd_a_path_and_a_variable() {
        for good in ["alice", "a.b-c_d", "_x", "A1", &"a".repeat(32)] {
            assert!(valid_name(good), "{good}");
        }
        for bad in [
            "",
            "1a",
            "-a",
            "a:b",
            "a b",
            "a\nroot:x:0:0",
            "../a",
            "a/b",
            "é",
            &"a".repeat(33),
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_root_alias_is_the_persons_name_on_id_0_listed_before_root_and_has_no_sudo() {
        let made = plan("alice", Rights::RootAlias, Path::new("/home")).expect("planned");
        assert_eq!(made.id, 0);
        assert_eq!(
            lines(&made.passwd)[..2],
            [
                "alice:x:0:0:alice:/home/alice:/bin/sh",
                "root:x:0:0:root:/root:/bin/sh"
            ]
        );
        assert_eq!(lines(&made.group)[..2], ["alice:x:0:", "root:x:0:"]);
        assert!(made.sudoers.is_none());
        let env = made.environment;
        assert!(env.contains(&("USER", "alice".to_owned())));
        assert!(env.contains(&("HOME", "/home/alice".to_owned())));
        assert!(env.contains(&("HOSTNAME", "alice".to_owned())));
    }

    #[test]
    fn a_person_with_sudo_is_user_1000_and_may_run_anything_with_no_password() {
        let made = plan("bob", Rights::Sudo, Path::new("/home")).expect("planned");
        assert_eq!(made.id, SUDO_UID);
        assert_eq!(
            lines(&made.passwd)[0],
            "bob:x:1000:1000:bob:/home/bob:/bin/sh"
        );
        assert_eq!(lines(&made.group)[0], "bob:x:1000:");
        assert_eq!(
            made.sudoers.as_deref(),
            Some("bob ALL=(ALL) NOPASSWD:ALL\n")
        );
    }

    #[test]
    fn a_person_named_root_is_listed_once() {
        let made = plan("root", Rights::RootAlias, Path::new("/home")).expect("planned");
        assert_eq!(made.passwd.matches("root:x:").count(), 1, "{}", made.passwd);
        assert_eq!(made.group.matches("root:x:").count(), 1, "{}", made.group);
    }

    #[test]
    fn a_name_that_is_not_a_name_makes_no_plan() {
        assert!(plan("a:b", Rights::RootAlias, Path::new("/home")).is_err());
        assert!(plan("", Rights::Sudo, Path::new("/home")).is_err());
    }

    #[test]
    fn rights_are_read_as_the_settings_and_the_kind_spell_them() {
        assert_eq!("root-alias".parse(), Ok(Rights::RootAlias));
        assert_eq!("root_alias".parse(), Ok(Rights::RootAlias));
        assert_eq!("sudo".parse(), Ok(Rights::Sudo));
        assert!("admin".parse::<Rights>().is_err());
    }

    #[test]
    fn the_files_replace_a_link_and_the_folders_are_made_once() {
        let base =
            crate::test_isolation::temp_dir().join(format!("canoa-entry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (etc, run, home) = (base.join("etc"), base.join("run"), base.join("home"));
        std::fs::create_dir_all(&etc).expect("made");
        let elsewhere = base.join("elsewhere");
        std::fs::write(&elsewhere, "untouched").expect("written");
        std::os::unix::fs::symlink(&elsewhere, etc.join("passwd")).expect("a link");
        let made = plan("alice", Rights::RootAlias, &home).expect("planned");
        apply(&made, &etc, &run).expect("applied");
        assert_eq!(
            std::fs::read_to_string(etc.join("passwd")).expect("read"),
            made.passwd
        );
        assert_eq!(
            std::fs::read_to_string(&elsewhere).expect("read"),
            "untouched",
            "the file a link named was not written through"
        );
        assert!(run.join("alice").is_dir());
        assert!(home.join("alice").is_dir());
        assert!(!etc.join("sudoers").exists());
        // Run again: a folder that is there is left as it is.
        std::fs::write(home.join("alice").join("kept"), "x").expect("written");
        apply(&made, &etc, &run).expect("applied twice");
        assert!(home.join("alice").join("kept").exists());
        let sudo = plan("bob", Rights::Sudo, &home).expect("planned");
        apply(&sudo, &etc, &run).expect("applied");
        let mode = std::fs::metadata(etc.join("sudoers"))
            .expect("made")
            .permissions();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777,
            0o440
        );
        std::fs::remove_dir_all(&base).expect("cleaned");
    }
}
