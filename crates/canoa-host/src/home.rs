//! The directory of a host's identity and trust store, and the lock that keeps two hosts off it. The directory's layout is
//! [`agentic_peer::home`]'s; this names any directory rather than only the one this user's environment gives.
//!
//! The lock is the operating system's, so a holder that dies gives it up however it died and a process id used again by
//! something else proves nothing. On Unix it is on the home's directory itself, which no file removed from it takes away;
//! Windows locks no directory, so there it is on `host.lock`, held open with no leave to delete or rename it. Whoever holds
//! it writes `host.holder`: Windows refuses to read a file another process has locked, and that file is only what a second
//! host says, never what decides.
//!
//! Dropping a [`HomeLock`] gives it up; `host.lock` itself stays, since removing a file another host may be locking would
//! let two hold "the" lock at once.

use alloc::string::{String, ToString};
use core::fmt;
use core::time::Duration;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use agentic_peer::home;
use cabuya::Error;
use cabuya::auth::{Identity, Method};
use coqui_peer::storage::Folder;
use coqui_peer_webcrypto::TrustStore;
use serde_json::{Value, json};

/// The file the operating system's lock is taken on, where a directory cannot be locked.
#[cfg(not(unix))]
const LOCK_FILE: &str = "host.lock";
/// The file saying who holds the lock.
const HOLDER_FILE: &str = "host.holder";
/// The most of [`HOLDER_FILE`] read; a holder's name is short.
const MAX_HOLDER: u64 = 4096;
/// The longest holder's name kept.
const MAX_NAME: usize = 64;
/// How long a host that found the lock taken waits for its holder to have said who it is.
const HOLDER_WAIT: Duration = Duration::from_millis(500);

/// A host's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    dir: PathBuf,
}

/// Who holds a home.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Holder {
    /// What it calls itself: `canoa`, or `CanoaUI`.
    pub name: String,
    /// Its process id.
    pub pid: u32,
}

/// Why a home could not be locked.
#[derive(Debug)]
#[non_exhaustive]
pub enum LockError {
    /// Another host holds it; `holder` is `None` while it has not yet said who it is.
    Held {
        /// The home.
        dir: PathBuf,
        /// Who.
        holder: Option<Holder>,
    },
    /// The directory or the lock's file could not be used.
    Io {
        /// The home.
        dir: PathBuf,
        /// Why.
        source: io::Error,
    },
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Held {
                dir,
                holder: Some(holder),
            } => write!(
                f,
                "{} (process {}) already hosts this home, {}: stop it, or give this one another AGENTIC_PEER_HOME",
                holder.name,
                holder.pid,
                dir.display()
            ),
            Self::Held { dir, holder: None } => write!(
                f,
                "another host already hosts this home, {}: stop it, or give this one another AGENTIC_PEER_HOME",
                dir.display()
            ),
            Self::Io { dir, source } => {
                write!(f, "the home {} cannot be locked: {source}", dir.display())
            }
        }
    }
}

impl core::error::Error for LockError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Held { .. } => None,
        }
    }
}

/// A home locked for one host; dropping it gives the home up.
#[derive(Debug)]
pub struct HomeLock {
    /// Held open for the lock, which ends when it closes.
    _file: File,
    holder_file: PathBuf,
}

impl Drop for HomeLock {
    fn drop(&mut self) {
        // Before the lock ends, so no later holder's file is removed.
        let _ = fs::remove_file(&self.holder_file);
    }
}

impl Home {
    /// The home at `dir`.
    #[must_use]
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// This user's home: `AGENTIC_PEER_HOME`, else `.canoa` in the user's home folder (`%USERPROFILE%\.canoa`
    /// on Windows), never a folder named after the library that keeps the identity.
    ///
    /// # Errors
    ///
    /// [`Error::Identity`] when no directory can be worked out for this user.
    pub fn of_user() -> Result<Self, Error> {
        crate::isolated();
        user_dir(
            std::env::var_os(home::HOME_ENV)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from),
            crate::user_home(),
        )
        .map(Self::at)
        .ok_or_else(|| Error::Identity("no home directory for this user".to_owned()))
    }

    /// Its directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The identity of `method`, made when absent; with no method, the one the home records, else the one it holds, else a
    /// new one of the default method. It then records that method, as [`agentic_peer::home`] does for its own.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when it cannot be read or written; [`Error::Identity`] when it is no key of its method, when the
    /// recorded method names none, or when no method is named and the home holds identities of both.
    pub fn identity(&self, method: Option<Method>) -> Result<Identity, Error> {
        home::identity_in(&self.folder(), method)
    }

    /// The Noise key of this home (`identity-noise`), made when absent: the key an application in this process proves and pairs
    /// with, which is the key a host of this home proves with when its method is Noise. It never writes the method file, so
    /// asking for it on a home that records `webcrypto` leaves that home's own key and its paired clients as they were.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the file cannot be read or written; [`Error::Identity`] when it holds a key of another method.
    pub fn noise_identity(&self) -> Result<Identity, Error> {
        Identity::open_or_create(
            &self.folder(),
            home::identity_file(Method::Noise),
            Method::Noise,
        )
    }

    /// The method this home records in its method file, if any.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the file cannot be read; [`Error::Identity`] when it names no method.
    pub fn recorded(&self) -> Result<Option<Method>, Error> {
        home::chosen_method_in(&self.folder())
    }

    /// The trust store, its records under `peers/peers` in the home. Nothing is read or written until it is used, so a
    /// directory that cannot be used is an error of the calls that need it.
    #[must_use]
    pub fn store(&self) -> TrustStore {
        TrustStore::open(Folder::at(self.dir.join("peers").join("peers")))
    }

    /// The home as the storage its keys are records of.
    fn folder(&self) -> Folder {
        Folder::at(&self.dir)
    }

    /// Takes this home for one host, calling it `name` to any other that finds it held. A lock a dead process held is free,
    /// however that process ended.
    ///
    /// # Errors
    ///
    /// [`LockError::Held`] when another host holds it, in this process or another; [`LockError::Io`] when the directory or
    /// the file cannot be used.
    pub fn lock(&self, name: &str) -> Result<HomeLock, LockError> {
        let failed = |source| LockError::Io {
            dir: self.dir.clone(),
            source,
        };
        fs::create_dir_all(&self.dir).map_err(failed)?;
        let file = lock_target(&self.dir).map_err(failed)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(LockError::Held {
                    dir: self.dir.clone(),
                    holder: self.holder_when_said(),
                });
            }
            Err(TryLockError::Error(source)) => return Err(failed(source)),
        }
        let holder_file = self.dir.join(HOLDER_FILE);
        // Only what another host says depends on it; a name left by a dead holder must not outlive a failed write.
        if write_holder(&holder_file, name).is_err() {
            let _ = fs::remove_file(&holder_file);
        }
        Ok(HomeLock {
            _file: file,
            holder_file,
        })
    }

    /// Whether a host holds this home now, without taking it or writing anything: a home with no directory is free.
    ///
    /// # Errors
    ///
    /// [`LockError::Held`] when a host holds it; [`LockError::Io`] when the lock's file cannot be used.
    pub fn probe(&self) -> Result<(), LockError> {
        if !self.dir.is_dir() {
            return Ok(());
        }
        let failed = |source| LockError::Io {
            dir: self.dir.clone(),
            source,
        };
        let file = lock_target(&self.dir).map_err(failed)?;
        match file.try_lock() {
            Ok(()) => Ok(()),
            Err(TryLockError::WouldBlock) => Err(LockError::Held {
                dir: self.dir.clone(),
                holder: self.holder_when_said(),
            }),
            Err(TryLockError::Error(source)) => Err(failed(source)),
        }
    }

    /// Who holds this home, by what it wrote; `None` while nobody says.
    #[must_use]
    pub fn holder(&self) -> Option<Holder> {
        read_holder(&self.dir.join(HOLDER_FILE))
    }

    /// The holder, given a moment to write: it writes just after it takes the lock.
    fn holder_when_said(&self) -> Option<Holder> {
        let until = std::time::Instant::now() + HOLDER_WAIT;
        loop {
            let holder = self.holder();
            if holder.is_some() || std::time::Instant::now() >= until {
                return holder;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The directory a host with no home named uses: `named` (the library's override variable), else `.canoa` in `user`, the
/// person's home folder.
fn user_dir(named: Option<PathBuf>, user: Option<PathBuf>) -> Option<PathBuf> {
    named.or_else(|| user.map(|user| user.join(canoa::brand::HOME_DIR)))
}

/// What the lock is taken on: see the module's documentation.
#[cfg(unix)]
fn lock_target(dir: &Path) -> io::Result<File> {
    File::open(dir)
}

/// What the lock is taken on: see the module's documentation.
#[cfg(not(unix))]
fn lock_target(dir: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        /// `FILE_SHARE_READ | FILE_SHARE_WRITE`: others may open it, and none may delete or rename it while it is held.
        const SHARE_BUT_NOT_DELETE: u32 = 0x1 | 0x2;
        options.share_mode(SHARE_BUT_NOT_DELETE);
    }
    options.open(dir.join(LOCK_FILE))
}

/// Writes who holds the home whole, beside its place and then over it, so that nobody reads half of it.
fn write_holder(file: &Path, name: &str) -> io::Result<()> {
    let name: String = name
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_NAME)
        .collect();
    let text = json!({ "pid": std::process::id(), "name": name }).to_string();
    crate::replace::write_file(file, text.as_bytes(), crate::replace::SHARED)
}

fn read_holder(file: &Path) -> Option<Holder> {
    let mut text = String::new();
    File::open(file)
        .ok()?
        .take(MAX_HOLDER)
        .read_to_string(&mut text)
        .ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let name: String = value
        .get("name")?
        .as_str()?
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_NAME)
        .collect();
    Some(Holder {
        name: if name.is_empty() {
            "another host".to_string()
        } else {
            name
        },
        pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use agentic_peer::home::METHOD_FILE;

    use super::*;

    fn fresh(name: &str) -> PathBuf {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-home-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    /// Takes the home once the lock just given up is free. A thread of this process that forks a child holds a copy of the
    /// lock's descriptor until the child execs, which under load takes long enough for a lock taken at once to find it held.
    fn lock_when_free(home: &Home, name: &str) -> HomeLock {
        let until = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            match home.lock(name) {
                Ok(lock) => return lock,
                Err(LockError::Held { .. }) if std::time::Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(failure) => panic!("a lock given up is free: {failure:?}"),
            }
        }
    }

    #[test]
    fn the_noise_identity_is_made_once_and_never_records_a_method() {
        let dir = fresh("noise-identity");
        let home = Home::at(&dir);
        let first = home.noise_identity().expect("made");
        assert_eq!(
            home.noise_identity().expect("read").peer_id(),
            first.peer_id()
        );
        let mut names: Vec<_> = fs::read_dir(&dir)
            .expect("the home exists")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["identity-noise"]);
        assert_eq!(home.recorded().expect("readable"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_webcrypto_home_keeps_its_method_when_the_noise_identity_is_asked_for() {
        let dir = fresh("noise-beside-webcrypto");
        let home = Home::at(&dir);
        let web = home.identity(Some(Method::WebCrypto)).expect("made");
        assert_eq!(home.recorded().expect("readable"), Some(Method::WebCrypto));
        let noise = home.noise_identity().expect("made beside it");
        assert_eq!(noise.method(), Method::Noise);
        assert_eq!(home.recorded().expect("readable"), Some(Method::WebCrypto));
        assert_eq!(
            home.identity(None).expect("the host's own").peer_id(),
            web.peer_id()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A PEM block of `label` around `body`.
    fn pem(label: &str, body: &[&str]) -> String {
        format!(
            "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
            body.join("\n")
        )
    }

    /// The files an earlier build wrote for a home with a key of each method and one paired device of each. The keys were made
    /// for this test, and nobody is paired with them.
    #[test]
    fn a_home_an_earlier_build_wrote_keeps_its_identity_and_paired_devices() {
        const WEB_DEVICE: &str = "aab9e3dc8acd6e6581606f684b193aab50ff265eb16c482af957a4dd58b190bd";
        const NOISE_DEVICE: &str =
            "f186ba7c74376e4d046229f7b3994a7f13c88e71a14192bc4092610979a6cfe3";
        let dir = fresh("earlier-build");
        let accepted = dir.join("peers").join("peers").join("accepted");
        fs::create_dir_all(&accepted).expect("made");
        fs::create_dir_all(dir.join("peers").join("peers").join("waiting")).expect("made");
        let write = |file: PathBuf, text: String| fs::write(file, text).expect("written");
        write(
            dir.join("identity"),
            pem(
                "PRIVATE KEY",
                &[
                    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgSWI72Qk7wPdxHjFe",
                    "6xguaN708HDaSOLVf4Ox/egiCaOhRANCAAQnMfc/aTg6rA9KV7hjWrMreWaAx7Uh",
                    "metNUFQbpVRqY7EyO0Jqx/NDyYLtFj4yzaWuvBTKA2sdEenBSfTCmeaJ",
                ],
            ),
        );
        write(
            dir.join("identity-noise"),
            pem(
                "PRIVATE KEY",
                &["MC4CAQAwBQYDK2VuBCIEIGdPntIgKOZnEjmDqePLcXhahBGm5ZVELSOvJSUXHThY"],
            ),
        );
        write(dir.join(METHOD_FILE), "webcrypto\n".to_owned());
        write(
            accepted.join(format!("{WEB_DEVICE}.pem")),
            format!(
                "Method: webcrypto\n{}",
                pem(
                    "PUBLIC KEY",
                    &[
                        "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAESvg9xJ+UE3ajPnwwINyu0fgxNgM9",
                        "bGkuU13cQqbcfMyQkTRvEOAKMnPlwRIb0jlviNi46/IPTAFDfu6DxOziVA==",
                    ],
                )
            ),
        );
        write(
            accepted.join(format!("{NOISE_DEVICE}.pem")),
            format!(
                "Method: noise\n{}",
                pem(
                    "PUBLIC KEY",
                    &["MCowBQYDK2VuAyEAmd2tk/WIRC6nJ0n6kLTS9Tl8utH0v49DqGINEQgedxU="],
                )
            ),
        );

        let home = Home::at(&dir);
        assert_eq!(home.recorded().expect("readable"), Some(Method::WebCrypto));
        let own = home.identity(None).expect("the home's key");
        assert_eq!(own.method(), Method::WebCrypto);
        assert_eq!(
            own.peer_id().to_string(),
            "sha256:c1665fc794e4f3939ef3bc42b7da09e3412183c5588468227a72004483a9eadb"
        );
        assert_eq!(
            home.noise_identity()
                .expect("the Noise key")
                .peer_id()
                .to_string(),
            "sha256:c5a615ce9b4004171c67cc693449bd8b33760d4e3e42b623194119de52c6b5f7"
        );
        let paired: Vec<String> = crate::peers::list(&home.store())
            .expect("listed")
            .into_iter()
            .filter(|peer| peer.state == crate::peers::PeerState::Accepted)
            .map(|peer| peer.id.to_string())
            .collect();
        assert_eq!(
            paired,
            [
                format!("sha256:{WEB_DEVICE}"),
                format!("sha256:{NOISE_DEVICE}")
            ]
        );
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_home_with_none_named_is_the_brands_folder_in_the_persons_home_folder() {
        let user = |path: &str| Some(PathBuf::from(path));
        for path in ["/home/me", "/Users/me", r"C:\Users\me"] {
            assert_eq!(
                user_dir(None, user(path)),
                Some(PathBuf::from(path).join(canoa::brand::HOME_DIR))
            );
        }
        assert_eq!(user_dir(None, None), None);
    }

    #[test]
    fn the_peer_library_variable_still_names_the_home() {
        assert_eq!(
            user_dir(Some("/elsewhere".into()), Some("/home/me".into())),
            Some(PathBuf::from("/elsewhere"))
        );
        assert_eq!(
            user_dir(Some("/elsewhere".into()), None),
            Some(PathBuf::from("/elsewhere"))
        );
    }

    #[test]
    fn a_second_lock_on_a_home_says_who_holds_it() {
        let dir = fresh("held");
        let home = Home::at(&dir);
        let lock = home.lock("CanoaUI").expect("a free home locks");
        let refused = home.lock("canoa").expect_err("it is held");
        let LockError::Held { holder, .. } = &refused else {
            panic!("{refused}");
        };
        let holder = holder.as_ref().expect("it said who");
        assert_eq!(holder.name, "CanoaUI");
        assert_eq!(holder.pid, std::process::id());
        let said = refused.to_string();
        assert!(said.contains("CanoaUI"), "{said}");
        assert!(said.contains(&std::process::id().to_string()), "{said}");
        drop(lock);
        drop(lock_when_free(&home, "canoa"));
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn dropping_the_lock_leaves_nobody_named() {
        let dir = fresh("gone");
        let home = Home::at(&dir);
        drop(home.lock("canoa").expect("a free home locks"));
        assert_eq!(home.holder(), None);
        #[cfg(windows)]
        assert!(dir.join(LOCK_FILE).exists(), "the lock's file stays");
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_holder_file_left_by_the_dead_does_not_hold_the_home() {
        let dir = fresh("dead");
        fs::create_dir_all(&dir).expect("made");
        fs::write(
            dir.join(HOLDER_FILE),
            r#"{"pid": 4294967295, "name": "dead"}"#,
        )
        .expect("written");
        let home = Home::at(&dir);
        let lock = home.lock("canoa").expect("nothing holds the lock");
        assert_eq!(
            home.holder().map(|holder| holder.name),
            Some("canoa".to_owned())
        );
        drop(lock);
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_holders_name_cannot_write_on_the_terminal() {
        let dir = fresh("control");
        fs::create_dir_all(&dir).expect("made");
        fs::write(
            dir.join(HOLDER_FILE),
            r#"{"pid": 7, "name": "evil\u001b[2J\nname"}"#,
        )
        .expect("written");
        assert_eq!(
            Home::at(&dir).holder(),
            Some(Holder {
                name: "evil[2Jname".to_owned(),
                pid: 7,
            })
        );
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_held_home_stays_held_when_its_lock_file_is_removed() {
        let dir = fresh("removed");
        let home = Home::at(&dir);
        let lock = home.lock("CanoaUI").expect("a free home locks");
        // Windows refuses this while the lock is held; on Unix nothing of the lock is in a file.
        let _ = fs::remove_file(dir.join("host.lock"));
        let second = home.lock("canoa");
        assert!(
            matches!(second, Err(LockError::Held { .. })),
            "two hosts on one home: {second:?}"
        );
        drop(second);
        drop(lock);
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[cfg(unix)]
    #[test]
    fn saying_who_holds_a_home_writes_through_no_link() {
        let dir = fresh("link");
        fs::create_dir_all(&dir).expect("made");
        let target = dir.join("elsewhere");
        fs::write(&target, "kept").expect("written");
        let planted = dir.join(format!("{HOLDER_FILE}.{}", std::process::id()));
        std::os::unix::fs::symlink(&target, &planted).expect("a link");
        let lock = Home::at(&dir).lock("canoa").expect("a free home locks");
        assert_eq!(fs::read_to_string(&target).expect("read"), "kept");
        drop(lock);
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_home_keeps_its_method_as_the_peer_crate_does() {
        let dir = fresh("method");
        let home = Home::at(&dir);
        let first = home.identity(None).expect("made");
        assert_eq!(first.method(), Method::DEFAULT);
        assert_eq!(
            home.identity(None).expect("read").peer_id(),
            first.peer_id()
        );
        let other = Method::ALL
            .into_iter()
            .find(|method| *method != Method::DEFAULT)
            .expect("two methods");
        let moved = home.identity(Some(other)).expect("made");
        assert_eq!(moved.method(), other);
        assert_ne!(moved.peer_id(), first.peer_id());
        assert_eq!(
            home.identity(None).expect("read").peer_id(),
            moved.peer_id()
        );
        fs::remove_file(dir.join(METHOD_FILE)).expect("removed");
        assert!(home.identity(None).is_err(), "both, and none named");
        fs::remove_dir_all(&dir).expect("removed");
    }
}

#[cfg(test)]
mod write_tests {
    use super::*;
    use crate::replace::proof;

    #[test]
    fn who_holds_the_home_is_whole_with_nothing_beside_it_and_keeps_its_mode() {
        let dir = proof::folder("holder");
        let file = dir.join("holder.json");
        write_holder(&file, "first").expect("written");
        write_holder(&file, "CanoaUI").expect("written");
        assert_eq!(
            read_holder(&file).map(|holder| holder.name),
            Some("CanoaUI".to_owned())
        );
        assert_eq!(proof::names(&dir), ["holder.json"]);
        #[cfg(unix)]
        {
            proof::set_mode(&file, 0o640);
            write_holder(&file, "again").expect("written");
            assert_eq!(proof::mode(&file), 0o640);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
