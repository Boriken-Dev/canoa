//! A provider that can be locked, and how the vault unlocks it. An entry's lock state is what its provider says (`unlocked`, `locked`
//! or `unavailable`); a locked one is opened in one of three ways, tried in this order when nobody is asked:
//!
//! 1. **By another entry.** `unlock_with = "entry:name"` on the entry names the secret that unlocks it; the host reads it from that
//!    entry (which may itself be locked and opened the same way, a few levels deep) and gives it to the provider.
//! 2. **By what the person typed before.** A password typed to unlock an entry is kept as the form keeps any secret: once (not
//!    kept), for the session, until Canoa closes or for a time. A store that stays unlocked after one unlock needs no more than
//!    "once"; one that locks again is opened by the kept password without asking.
//! 3. **By asking the person.** The caller puts the form and hands the answer to [`Vault::unlock_typed`]; a provider that takes no
//!    password from the host opens its own prompt, which [`Vault::unlock_by_prompt`] waits for.
//!
//! An unlock secret is kept apart from the secrets agents ask for by name, so no request for a secret can reach it, and nothing
//! here puts it in a log, an error or a listing.

use std::collections::HashMap;
use std::sync::Arc;

use canoa::secret_provider::{Lock, LockState, SecretProvider, Unlocking};
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::ProviderError;
use zeroize::Zeroizing;

use super::{Cached, MAX_DEPTH, Scope, Vault, lock as guard};
use crate::secrets::settings::{Entry, Keep, Settings, Taken};

/// What the vault says of an entry that can be locked, for the table the person sees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntryLock {
    pub(crate) state: LockState,
    /// Why it is not unlocked, in words that hold no secret.
    pub(crate) why: Option<String>,
    /// Whether the host can give it a password (otherwise it asks the person itself).
    pub(crate) takes_secret: bool,
    /// Whether there is no store yet and that password makes it.
    pub(crate) makes_store: bool,
    /// The entry and the secret that unlock it without asking, when the settings name them.
    pub(crate) unlock_with: Option<Taken>,
}

impl EntryLock {
    fn of(lock: Lock, entry: &Entry) -> Self {
        Self {
            state: lock.state,
            why: lock.why,
            takes_secret: lock.takes_secret,
            makes_store: lock.makes_store,
            unlock_with: entry.unlock_with.clone(),
        }
    }

    /// The state as the control channel and the settings page carry it.
    pub(crate) fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "state": match self.state {
                LockState::Unlocked => "unlocked",
                LockState::Locked => "locked",
                _ => "unavailable",
            },
            "why": self.why,
            "takes_secret": self.takes_secret,
            "makes_store": self.makes_store,
            "unlock_with": self.unlock_with.as_ref().map(|taken| format!("{}:{}", taken.entry, taken.name)),
        })
    }
}

/// How an unlock that asks no one ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// It is unlocked.
    Yes,
    /// It is locked and nothing the host holds unlocks it: the person is to be asked.
    NeedsSecret,
}

fn words(error: &ProviderError) -> String {
    error.message.to_string()
}

/// Whether the provider said the secret it was given is not the one.
fn is_wrong(error: &ProviderError) -> bool {
    error.status == Status::GUATIAO_ERR_BAD_VALUE
}

impl Vault {
    /// The provider of `entry`, its lock state and whether it can be locked at all; `None` when it cannot.
    fn lockable(
        &self,
        settings: &Settings,
        entry_name: &str,
        entry: &Entry,
        depth: usize,
    ) -> Option<LockedProvider> {
        let catalog = self.catalog();
        if !catalog.info(&entry.provider)?.can_lock {
            return None;
        }
        let provider = match self.made(&catalog, settings, entry_name, entry, depth) {
            Ok(provider) => provider,
            Err(why) => {
                return Some(LockedProvider {
                    provider: None,
                    lock: Lock::unavailable(why),
                });
            }
        };
        let lock = provider
            .lock(self.spawner(), &crate::reach::host())
            .unwrap_or_else(|error| Lock::unavailable(words(&error)));
        Some(LockedProvider {
            provider: Some(provider),
            lock,
        })
    }

    /// What the entry `entry_name` says of its lock, or `None` when its provider cannot be locked.
    pub(crate) fn lock_of(&self, entry_name: &str) -> Option<EntryLock> {
        self.lock_in(&self.settings(), entry_name)
    }

    fn lock_in(&self, settings: &Settings, entry_name: &str) -> Option<EntryLock> {
        let entry = settings.entries.get(entry_name)?;
        let held = self.lockable(settings, entry_name, entry, 0)?;
        Some(EntryLock::of(held.lock, entry))
    }

    /// What every entry that can be locked says of its lock, by the entry's name: an entry that does not answer in time says so.
    pub(crate) fn locks(self: &Arc<Self>) -> HashMap<String, EntryLock> {
        let settings = Arc::new(self.settings());
        let catalog = self.catalog();
        let mut lockable: Vec<String> = Vec::new();
        for (name, entry) in &settings.entries {
            if catalog
                .info(&entry.provider)
                .is_some_and(|info| info.can_lock)
            {
                lockable.push(name.clone());
            }
        }
        let mut answers = self.ask_each("lock", &settings, lockable.clone(), Self::lock_in);
        let mut locks = HashMap::new();
        for name in lockable {
            let lock = answers.remove(&name).unwrap_or_else(|| {
                let entry = settings.entries.get(&name)?;
                Some(EntryLock::of(
                    Lock::unavailable(self.no_answer(&entry.provider)),
                    entry,
                ))
            });
            if let Some(lock) = lock {
                locks.insert(name, lock);
            }
        }
        locks
    }

    /// Unlocks `entry_name`, as the person asked, from what the host holds and asking nothing: by the entry its settings name, then by
    /// what the person typed before. Only this makes a store that is not there yet, and only from the entry its settings name.
    ///
    /// # Errors
    ///
    /// Why it cannot be opened at all (unavailable, or the secret another entry gave is wrong), in words that hold no secret.
    pub(crate) fn open_quietly(&self, entry_name: &str) -> Result<Opened, String> {
        let settings = self.settings();
        self.open_in(&settings, entry_name, 0, true)
    }

    pub(super) fn open_in(
        &self,
        settings: &Settings,
        entry_name: &str,
        depth: usize,
        makes: bool,
    ) -> Result<Opened, String> {
        let entry = settings
            .entries
            .get(entry_name)
            .ok_or_else(|| format!("there is no provider entry {entry_name}"))?;
        let Some(held) = self.lockable(settings, entry_name, entry, depth) else {
            return Ok(Opened::Yes);
        };
        let Some(provider) = held.provider else {
            return Err(held.lock.why.unwrap_or_default());
        };
        match held.lock.state {
            LockState::Unlocked => return Ok(Opened::Yes),
            LockState::Locked => {}
            _ => return Err(held.lock.why.unwrap_or_default()),
        }
        // A store that asks the person in a window of its own has no secret to give it, and opening that window is the person's
        // doing: a request for some other secret never does.
        if !held.lock.takes_secret || (held.lock.makes_store && !makes) {
            return Ok(Opened::NeedsSecret);
        }
        if let Some(taken) = &entry.unlock_with {
            if depth >= MAX_DEPTH {
                return Err(format!(
                    "{entry_name} is unlocked by a secret that is itself behind too many locked providers"
                ));
            }
            if let Some(answer) = self.ask_entry(settings, &taken.entry, &taken.name, depth + 1) {
                return match provider.unlock(
                    Unlocking::with(answer.value.as_str()),
                    self.spawner(),
                    &crate::reach::host(),
                ) {
                    Ok(()) => Ok(Opened::Yes),
                    Err(error) if is_wrong(&error) => Err(format!(
                        "the secret {} gives as {} does not unlock {entry_name}: {}",
                        taken.entry,
                        taken.name,
                        words(&error)
                    )),
                    Err(error) => Err(words(&error)),
                };
            }
            tracing::info!(
                entry = entry_name,
                source = taken.entry,
                "the secret that unlocks an entry is not held"
            );
        }
        if !held.lock.makes_store
            && let Some(remembered) = self.remembered_unlock(entry_name)
        {
            return match provider.unlock(
                Unlocking::with(remembered.as_str()),
                self.spawner(),
                &crate::reach::host(),
            ) {
                Ok(()) => Ok(Opened::Yes),
                Err(error) if is_wrong(&error) => {
                    // What was kept no longer opens it (the password changed): it is asked for again.
                    guard(&self.unlocks).remove(entry_name);
                    Ok(Opened::NeedsSecret)
                }
                Err(error) => Err(words(&error)),
            };
        }
        Ok(Opened::NeedsSecret)
    }

    /// Unlocks `entry_name` with `secret`, which the person typed, and keeps it as `keep` says (the id the form offered it by; once
    /// keeps nothing) so that the entry is opened again without asking if it locks again. A secret that does not unlock it is
    /// refused and kept nowhere.
    ///
    /// # Errors
    ///
    /// The provider's words, which hold no secret: the secret is not the one, or the entry cannot be unlocked.
    pub(crate) fn unlock_typed(
        &self,
        entry_name: &str,
        secret: &str,
        keep: &str,
    ) -> Result<(), String> {
        let keep = Keep::parse(keep)
            .filter(|keep| *keep != Keep::Store)
            .ok_or("that is not a way to keep a secret")?;
        let provider = self.lockable_provider(entry_name)?;
        provider
            .unlock(
                Unlocking::with(secret),
                self.spawner(),
                &crate::reach::host(),
            )
            .map_err(|error| words(&error))?;
        self.keep_unlock(entry_name, secret, keep);
        crate::setup::changed();
        Ok(())
    }

    /// Unlocks `entry_name` through its provider's own prompt, which the person answers where the provider shows it, and waits.
    ///
    /// # Errors
    ///
    /// The provider's words when the prompt was not answered or did not unlock it.
    pub(crate) fn unlock_by_prompt(&self, entry_name: &str) -> Result<(), String> {
        self.lockable_provider(entry_name)?
            .unlock(Unlocking::without(), self.spawner(), &crate::reach::host())
            .map_err(|error| words(&error))
            .inspect(|()| crate::setup::changed())
    }

    fn lockable_provider(&self, entry_name: &str) -> Result<Arc<dyn SecretProvider>, String> {
        let settings = self.settings();
        let entry = settings
            .entries
            .get(entry_name)
            .ok_or_else(|| format!("there is no provider entry {entry_name}"))?;
        self.lockable(&settings, entry_name, entry, 0)
            .ok_or_else(|| format!("{entry_name} cannot be locked"))?
            .provider
            .ok_or_else(|| format!("the provider entry {entry_name} cannot be reached"))
    }

    fn remembered_unlock(&self, entry_name: &str) -> Option<Zeroizing<String>> {
        let now = self.now();
        let mut kept = guard(&self.unlocks);
        kept.retain(|_, cached| cached.until.is_none_or(|until| until > now));
        kept.get(entry_name).map(|cached| cached.value.clone())
    }

    pub(super) fn keep_unlock(&self, entry_name: &str, secret: &str, keep: Keep) {
        // With no session to end it with, "for a session" is until Canoa closes, as for any secret typed in Settings.
        let (scope, ttl) = match keep {
            Keep::Once | Keep::Store => return,
            Keep::Session | Keep::Close => (Scope::Process, None),
            Keep::Ttl(seconds) => (Scope::Process, Some(seconds)),
        };
        let until = ttl.map(|seconds| self.now().saturating_add(seconds.saturating_mul(1000)));
        guard(&self.unlocks).insert(
            entry_name.to_owned(),
            Cached {
                value: Zeroizing::new(secret.to_owned()),
                scope,
                until,
                entry: entry_name.to_owned(),
            },
        );
    }

    /// Runs `call` on the provider `entry` made, and once more after unlocking it quietly when the provider answered that it is
    /// locked: a read of a secret that was kept in a locked store is answered, not refused.
    pub(super) fn unlocking<T>(
        &self,
        settings: &Settings,
        entry_name: &str,
        depth: usize,
        provider: &dyn SecretProvider,
        call: impl Fn(&dyn SecretProvider) -> Result<T, ProviderError>,
    ) -> Result<T, ProviderError> {
        let first = call(provider);
        let Err(error) = &first else {
            return first;
        };
        if error.status != Status::GUATIAO_ERR_GONE {
            return first;
        }
        let locked = provider
            .lock(self.spawner(), &crate::reach::host())
            .is_ok_and(|lock| lock.state == LockState::Locked);
        if !locked {
            return first;
        }
        match self.open_in(settings, entry_name, depth, false) {
            Ok(Opened::Yes) => call(provider),
            Ok(Opened::NeedsSecret) => first,
            Err(why) => {
                tracing::info!(entry = entry_name, "an entry was not unlocked: {why}");
                first
            }
        }
    }
}

/// A provider with its lock state.
struct LockedProvider {
    provider: Option<Arc<dyn SecretProvider>>,
    lock: Lock,
}
