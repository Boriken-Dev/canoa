//! Whether the operating system's credential store can be read now, and how it is unlocked.
//!
//! The Secret Service on Linux keeps its collection behind a password. A daemon asks for it in a window of its own when something
//! reads the collection, which a host with no screen cannot answer: the call waits for ever. So the host asks the collection's
//! state first and says "locked" in place of making the call, and unlocks it in one of two ways:
//!
//! - **With the password**, through `gnome-keyring-daemon --unlock`, which reads the password on its standard input and hands it to
//!   the running daemon (or starts one and unlocks it). This is the daemon's own interface for a scripted unlock; the Secret
//!   Service's `Unlock` method has no place to put a password, only a prompt the daemon shows itself. It is used when that program is
//!   on the `PATH`.
//! - **Through the daemon's prompt**, `org.freedesktop.Secret.Service.Unlock` and the `Prompt` it returns, for a daemon whose
//!   password is typed in its own window (KeePassXC, KWallet). Waiting for the person there is bounded.
//!
//! Neither way trusts the program's or the prompt's own report: the collection's state is read again afterwards, and a collection that
//! is still locked after a password was given means the password was wrong.
//!
//! Windows' Credential Manager and the Keychain are not locked by this host's account, so they answer unlocked.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock, threads and the environment are std's"
)]

use canoa::secret_provider::{Lock, LockState};
use coqui_acp_api::ProcessSpawner;

use super::{KeyringStore, StoreError, UnlockError};

/// What a store says when a call is refused because it is locked: no platform text, and nothing a secret could be in.
pub(crate) const LOCKED: &str =
    "the operating system's credential store is locked: unlock it first";

impl KeyringStore {
    /// Whether the store can be read now. A store in the process's own memory is never locked.
    pub(crate) fn lock_state(&self) -> Lock {
        if self.backend.is_platform() {
            platform::state()
        } else {
            Lock::unlocked()
        }
    }

    /// Refuses with [`LOCKED`] when the store is locked, before a call that would wait for a prompt nobody can answer.
    pub(super) fn ensure_unlocked(&self) -> Result<(), StoreError> {
        if self.lock_state().state == LockState::Locked {
            return Err(StoreError(LOCKED.to_owned()));
        }
        Ok(())
    }

    /// Unlocks the store with `secret`, or through the daemon's own prompt with none.
    pub(super) fn unlock_store(
        &self,
        secret: Option<&str>,
        spawner: &dyn ProcessSpawner,
    ) -> Result<(), UnlockError> {
        if !self.backend.is_platform() {
            return Err(UnlockError::Unsupported);
        }
        platform::attempt(secret, spawner)?;
        // Neither the program's nor the prompt's own report is trusted: a store that is still locked after a password was given is a
        // store that password does not open.
        match platform::state().state {
            LockState::Unlocked => Ok(()),
            _ if secret.is_some() => Err(UnlockError::Wrong),
            _ => Err(UnlockError::Failed(
                "the credential store is still locked".to_owned(),
            )),
        }
    }
}

#[cfg(not(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
)))]
mod platform {
    use canoa::secret_provider::Lock;
    use coqui_acp_api::ProcessSpawner;

    use super::UnlockError;

    pub(super) fn state() -> Lock {
        Lock::unlocked()
    }

    pub(super) fn attempt(_: Option<&str>, _: &dyn ProcessSpawner) -> Result<(), UnlockError> {
        Err(UnlockError::Unsupported)
    }
}

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
mod platform {
    use std::ffi::OsStr;
    use std::sync::mpsc;
    use std::time::Duration;

    use canoa::secret_provider::Lock;
    use coqui_acp_api::{ErrorOutput, ProcessSpawner, SpawnSpec};
    use secret_service::Error;
    use secret_service::{EncryptionType, blocking::SecretService};

    use super::UnlockError;

    /// The program that unlocks a keyring from its standard input.
    const KEYRING_PROGRAM: &str = "gnome-keyring-daemon";
    /// The collection every client of the Secret Service reads and writes.
    const DEFAULT: &str = "default";
    /// How long the program may take to unlock, in milliseconds.
    const PROGRAM_WAIT: u64 = 20_000;
    /// How long the person has to answer the daemon's own prompt.
    const PROMPT_WAIT: Duration = Duration::from_secs(120);

    /// The program that takes a password on its input, when it is on `path`.
    pub(super) fn program_in(path: &OsStr) -> Option<&'static str> {
        std::env::split_paths(path)
            .any(|dir| dir.join(KEYRING_PROGRAM).is_file())
            .then_some(KEYRING_PROGRAM)
    }

    fn program() -> Option<&'static str> {
        program_in(&std::env::var_os("PATH")?)
    }

    pub(super) fn state() -> Lock {
        let takes_secret = program().is_some();
        let service = match SecretService::connect(EncryptionType::Plain) {
            Ok(service) => service,
            Err(error) => {
                return Lock::unavailable(format!("the Secret Service does not answer ({error})"));
            }
        };
        match service.get_collection_by_alias(DEFAULT) {
            Ok(collection) => match collection.is_locked() {
                Ok(false) => Lock::unlocked(),
                Ok(true) => Lock::locked(super::LOCKED, takes_secret),
                Err(error) => Lock::unavailable(format!(
                    "the Secret Service does not say whether it is locked ({error})"
                )),
            },
            // A keyring that was never made: the first password unlocks it by making one.
            Err(Error::NoResult) => Lock::locked(
                "the credential store has no default collection yet: unlock it to make one",
                takes_secret,
            ),
            Err(error) => Lock::unavailable(format!(
                "the Secret Service does not say whether it is locked ({error})"
            )),
        }
    }

    /// Gives the store `secret` through the program that takes one, or asks the daemon's own prompt when there is none.
    pub(super) fn attempt(
        secret: Option<&str>,
        spawner: &dyn ProcessSpawner,
    ) -> Result<(), UnlockError> {
        match (secret, program()) {
            (Some(secret), Some(program)) => with_password(program, secret, spawner),
            (Some(_), None) => Err(UnlockError::Failed(format!(
                "{KEYRING_PROGRAM} is not on the PATH, so the host cannot give the store its password"
            ))),
            (None, _) => through_prompt(),
        }
    }

    /// Runs `program --unlock` with `secret` on its standard input, no end of line after it, and waits for it to end.
    pub(super) fn with_password(
        program: &str,
        secret: &str,
        spawner: &dyn ProcessSpawner,
    ) -> Result<(), UnlockError> {
        let process = spawner
            .spawn(
                SpawnSpec::new(program)
                    .arg("--unlock")
                    .error_output(ErrorOutput::Discarded),
            )
            .map_err(|error| {
                UnlockError::Failed(format!("{program} could not start: {}", error.message()))
            })?;
        let written = process
            .write(secret.as_bytes())
            .and_then(|()| process.close_input());
        if written.is_err() {
            let _ = process.kill();
            return Err(UnlockError::Failed(format!(
                "{program} did not take the password"
            )));
        }
        match process.wait(PROGRAM_WAIT) {
            Ok(exit) if !exit.running => Ok(()),
            _ => {
                let _ = process.kill();
                Err(UnlockError::Failed(format!("{program} did not finish")))
            }
        }
    }

    /// Asks the daemon to unlock the default collection, which it does by a prompt of its own, and waits for the person there.
    fn through_prompt() -> Result<(), UnlockError> {
        let (done, wait) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("canoa-store-unlock".to_owned())
            .spawn(move || {
                let result = (|| {
                    let service = SecretService::connect(EncryptionType::Plain)?;
                    service.get_collection_by_alias(DEFAULT)?.unlock()
                })();
                let _ = done.send(result.map_err(|error| error.to_string()));
            });
        if started.is_err() {
            return Err(UnlockError::Failed(
                "the unlock could not be started".to_owned(),
            ));
        }
        match wait.recv_timeout(PROMPT_WAIT) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(why)) => Err(UnlockError::Failed(format!(
                "the credential store's own prompt did not unlock it ({why})"
            ))),
            Err(_) => Err(UnlockError::Failed(
                "nobody answered the credential store's own prompt in time".to_owned(),
            )),
        }
    }
}

#[cfg(all(
    test,
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
mod tests;
