//! One vault, through Guácara's library. The library lasts as long as the program: the host makes a provider for each call, and a
//! vault unlocked for one is open for the next.

use alloc::borrow::Cow;
use core::time::Duration;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use canoa::brand::PROGRAM;
use canoa::reach::HostReach;
use canoa::secret_provider::{
    Held, Keeping, Lock, Named, Names, Other, ProviderInfo, SecretProvider, Unlocking, VaultMark,
    name_problem,
};
use canoa::status::{bad_value, changed, internal, unavailable, unsupported};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use guacara::guacara_api::question::{MAX_TEXT, plain};
use guacara::guacara_api::{
    Acting, Caller, Field, ItemInfo, Listing, Lock as Standing, LockState, Looking, Outcome,
    Reference, Removing, Unlocking as Opening, VaultInfo, Writing,
};
use guacara::{Error, Guacara, InstanceSettings, Settings, field_of};
use guatiao::library::Registry;
use guatiao::schema::{SchemaRef, inline_refs};
use guatiao::{Map, Secret, ToValue, Value};

use crate::lent::Lent;

/// How long the system's own window for a vault is waited for.
const WINDOW: Duration = Duration::from_secs(120);
/// The field a secret Canoa keeps is in.
const VALUE: &str = "token";
/// The kind of the items Canoa makes.
pub(crate) const KIND: &str = "token";
/// What an item of this kind holds is good on the machine it was made on alone.
const SESSION: &str = "session";
const SESSION_HELD_BACK: &str = "that item is a session of the computer that made it, or does not say what it is, so it is not used: turn on use_sessions for this vault to use it";
/// The most pages a listing is followed for, so that a store that always has one more ends.
const MAX_PAGES: usize = 1000;

/// How many vaults stay ready; past it the one used longest ago is let go, and locked with that.
const MOST_KEPT: usize = 32;
/// The file in the host's home with the id a server knows this installation by, which is no secret.
const INSTALLATION: &str = "guacara-installation";
/// The name of the one instance each library has.
pub(crate) const VAULT: &str = "vault";
/// The action a vault that is not made yet offers, by the name every provider of the kind gives it.
const SET_UP: &str = "set_up";
const NOT_MADE: &str = "there is no vault here yet: the password you give it makes it";

struct Kept {
    /// Which entry of which host it is.
    place: String,
    registry: Arc<Registry>,
    instance: InstanceSettings,
    library: Guacara,
}

/// The libraries in use, with the vaults that were unlocked in them, the one used last at the end.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

fn kept() -> MutexGuard<'static, Vec<Kept>> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lets go of the vault kept under `place`, and locks it with that once no call uses it.
pub fn close(place: &str) {
    let gone = take(&mut kept(), place);
    // Outside the lock: a vault may have something to end.
    drop(gone);
}

fn take(kept: &mut Vec<Kept>, place: &str) -> Option<Kept> {
    let at = kept.iter().position(|held| held.place == place)?;
    Some(kept.remove(at))
}

/// The library's words, which name an item or a setting and hold no value.
fn said(error: &Error) -> String {
    plain(&error.to_string(), MAX_TEXT)
}

fn gone(error: &Error) -> ProviderError {
    unavailable(said(error))
}

/// A library over one instance. Says what is wrong with the settings now, and opens nothing. In `home` it keeps the id a server knows
/// this installation by, where the provider asks for one and the settings have none.
pub(crate) fn made(
    registry: &Arc<Registry>,
    instance: InstanceSettings,
    home: Option<&Path>,
) -> Result<Guacara, String> {
    let mut settings = Settings::default();
    // How long a value is kept is the entry's to say.
    settings.cache.enabled = false;
    settings.instances.insert(VAULT.to_owned(), instance);
    let mut library = Guacara::builder()
        .lends(Arc::clone(registry))
        .host(Lent)
        .settings(settings)
        .waits_for_window(WINDOW, |_| {});
    if let Some(home) = home {
        library = library.installation(home.join(INSTALLATION));
    }
    let library = library.build().map_err(|error| said(&error))?;
    library
        .describe(VAULT, &caller(false))
        .map_err(|error| said(&error))?;
    Ok(library)
}

/// The library kept under `place` when its settings are still these, else a new one in its place.
fn library(
    place: &str,
    registry: &Arc<Registry>,
    instance: InstanceSettings,
    home: Option<&Path>,
) -> Result<Guacara, String> {
    let held = |kept: &mut Vec<Kept>| {
        let held = take(kept, place)?;
        if !Arc::ptr_eq(&held.registry, registry) || held.instance != instance {
            return Some(Err(held));
        }
        let library = held.library.clone();
        kept.push(held);
        Some(Ok(library))
    };
    let mut before = held(&mut kept());
    if let Some(Ok(library)) = before {
        return Ok(library);
    }
    // Made outside the lock, so that no other vault waits for it.
    let library = made(registry, instance.clone(), home)?;
    let mut now = kept();
    if before.is_none() {
        // Another call may have made it meanwhile.
        before = held(&mut now);
        if let Some(Ok(library)) = before {
            return Ok(library);
        }
    }
    let evicted = (now.len() >= MOST_KEPT).then(|| now.remove(0));
    now.push(Kept {
        place: place.to_owned(),
        registry: Arc::clone(registry),
        instance,
        library: library.clone(),
    });
    drop(now);
    drop((before, evicted));
    Ok(library)
}

pub(crate) fn caller(attended: bool) -> Caller {
    let mut caller = Caller::new(PROGRAM);
    caller.attended = attended;
    caller
}

/// The item a name stands for, and the field of it: `item` or `item#field`. In an item's own id `#` is `%23`, and a `%` before 23 or 25 is `%25`.
fn parts(name: &str) -> Result<(String, Option<&str>), ProviderError> {
    if let Some(why) = name_problem(name) {
        return Err(bad_value(why));
    }
    let (item, field) = match name.split_once('#') {
        Some((item, field)) => (item, Some(field)),
        None => (name, None),
    };
    if item.is_empty() || field.is_some_and(str::is_empty) {
        return Err(bad_value(
            "a name is an item of the vault, or an item, # and one of its fields",
        ));
    }
    Ok((item.replace("%23", "#").replace("%25", "%"), field))
}

/// The name that [`parts`] reads as the item `id`. A `%` that is read as itself stays, so that a name something was kept under is the
/// one it is listed by.
fn name_of(id: &str) -> Cow<'_, str> {
    if id.contains("%2") || id.contains('#') {
        let id = id.replace("%25", "%2525").replace("%23", "%2523");
        Cow::Owned(id.replace('#', "%23"))
    } else {
        Cow::Borrowed(id)
    }
}

/// What says of an item that Canoa made it.
pub(crate) fn mark() -> Field {
    let mut mark = Field::new(PROGRAM, format!("Kept by {}", canoa::brand::NAME));
    mark.public = true;
    mark
}

/// Whether Canoa made the item.
fn is_own(item: &ItemInfo) -> bool {
    item.kind == KIND
        && item
            .fields
            .iter()
            .any(|field| field.public && field.name == PROGRAM)
}

/// Whether what the item holds may be used here: a session is good for what made it alone, and one that does not say what it is may be
/// one. What another program keeps in a store of this computer never says, and is used.
fn is_usable(item: &ItemInfo) -> bool {
    item.foreign || (!item.kind.is_empty() && item.kind != SESSION)
}

/// What an entry's settings let happen that is held back otherwise.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Lets {
    /// Sessions, and items that do not say what they are, are used.
    pub(crate) sessions: bool,
    /// Items Canoa did not make are changed and removed.
    pub(crate) others: bool,
    /// A program an agent started asks for the vault: the host's to look at.
    pub(crate) ask_for_agents: bool,
}

/// The field of the action that makes a vault which is not there yet, when a password is all the action asks for.
fn password_that_makes(lock: &Standing) -> Option<String> {
    if lock.state != LockState::Locked || lock.takes_secret {
        return None;
    }
    let action = lock.actions.iter().find(|action| action.name == SET_UP)?;
    let form = inline_refs(action.form.as_ref()?).ok()?;
    let form = SchemaRef::new(&form)?;
    let mut asked = form.fields().filter(|field| field.is_required());
    let password = asked.next().filter(|field| field.is_secret())?;
    asked.next().is_none().then(|| password.key().to_owned())
}

/// How a call to the library ended when it did not do what was asked.
pub(crate) enum Not {
    Outcome(Outcome, Option<String>),
    Failed(ProviderError),
}

impl From<Error> for Not {
    fn from(error: Error) -> Self {
        Self::Failed(match error {
            // Not the same as a vault that cannot be read: the name is wrong.
            Error::NoField { .. } => bad_value(said(&error)),
            _ => gone(&error),
        })
    }
}

impl From<ProviderError> for Not {
    fn from(error: ProviderError) -> Self {
        Self::Failed(error)
    }
}

impl Not {
    pub(crate) fn error(self) -> ProviderError {
        let (outcome, why) = match self {
            Self::Failed(error) => return error,
            Self::Outcome(outcome, why) => (outcome, why),
        };
        let with = |text: &str| match why.as_deref().map(|why| plain(why, MAX_TEXT)) {
            Some(why) if !why.is_empty() => format!("{text}: {why}"),
            _ => text.to_owned(),
        };
        match outcome {
            Outcome::Locked => unavailable(with("the vault is locked")),
            Outcome::Unreachable => unavailable(with("the vault cannot be reached")),
            Outcome::Unavailable => {
                unavailable(with("the vault is not available on this computer"))
            }
            Outcome::Waiting => unavailable(with("the vault waits for an answer")),
            Outcome::NeedsInput => unavailable(with(
                "the vault asks for a second step to sign in, which cannot be given here: use a sign-in that needs none, such as an API key",
            )),
            Outcome::Missing => bad_value(with("the vault has no such item")),
            Outcome::Ambiguous => bad_value(with("several items of the vault have that name")),
            Outcome::Conflict => changed(with("the item was changed meanwhile")),
            Outcome::Unsupported => unsupported(with("the vault does not do that")),
            Outcome::Sealed => bad_value(with("the vault does not give that value out")),
            _ => unavailable(with("the vault did not do it")),
        }
    }
}

fn done(outcome: Outcome, why: Option<String>) -> Result<(), Not> {
    if outcome.is_done() {
        Ok(())
    } else {
        Err(Not::Outcome(outcome, why))
    }
}

/// One vault of Guácara's as a `secret_provider`.
#[derive(Debug, Clone)]
pub struct GuacaraSecrets {
    library: Guacara,
    info: ProviderInfo,
    lets: Lets,
}

impl GuacaraSecrets {
    pub(crate) fn open(
        place: &str,
        registry: &Arc<Registry>,
        instance: InstanceSettings,
        home: Option<&Path>,
        info: &ProviderInfo,
        lets: Lets,
    ) -> Result<Self, String> {
        Ok(Self {
            library: library(place, registry, instance, home)?,
            info: info.clone(),
            lets,
        })
    }

    fn uses(&self, item: &ItemInfo) -> bool {
        self.lets.sessions || is_usable(item)
    }

    pub(crate) fn library(&self) -> &Guacara {
        &self.library
    }

    pub(crate) fn look(&self, id: &str) -> Result<ItemInfo, Not> {
        let mut looking = Looking::default();
        looking.item = id.to_owned();
        looking.caller = caller(false);
        let looked = match self.library.look(VAULT, looking) {
            // One that looks at no single item is searched through its listing.
            Err(Error::Fault {
                unsupported: true, ..
            }) => self.library.find(VAULT, id, &caller(false))?,
            looked => looked?,
        };
        done(looked.outcome, looked.why)?;
        looked
            .item
            .ok_or_else(|| internal("the vault did not say what the item is").into())
    }

    /// The item to be changed, or none when the vault has none of that name.
    fn to_change(&self, id: &str) -> Result<Option<ItemInfo>, ProviderError> {
        match self.look(id) {
            Ok(item) if is_own(&item) || (self.lets.others && self.uses(&item)) => Ok(Some(item)),
            Ok(item) if self.lets.others && !self.uses(&item) => Err(bad_value(SESSION_HELD_BACK)),
            Ok(_) => Err(bad_value(format!(
                "{} did not put that item in the vault, so it does not change it: turn on change_others for this vault to let it",
                canoa::brand::NAME
            ))),
            Err(Not::Outcome(Outcome::Missing, _)) => Ok(None),
            Err(not) => Err(not.error()),
        }
    }

    fn items(&self) -> Result<Vec<ItemInfo>, Not> {
        let mut items: Vec<ItemInfo> = Vec::new();
        let mut listing = Listing::default();
        listing.caller = caller(false);
        for _ in 0..MAX_PAGES {
            let listed = self.library.list(VAULT, listing.clone())?;
            done(listed.outcome, listed.why)?;
            items.extend(listed.items);
            match listed.next {
                Some(next) => listing.after = Some(next),
                None => return Ok(items),
            }
        }
        Err(unavailable("the vault's list does not end").into())
    }

    /// The vaults the names are of, which say so.
    fn marks(&self) -> Vec<VaultMark> {
        let told = self.library.vaults(VAULT, &caller(false));
        let vaults = told.map(|told| told.vaults).unwrap_or_default();
        let mark = |vault: VaultInfo| {
            let prefix = match vault.name.as_str() {
                "" => String::new(),
                name => format!("{}/", name_of(name)),
            };
            Some(VaultMark::new(prefix, vault.id?, vault.revision?))
        };
        vaults.into_iter().filter_map(mark).collect()
    }

    fn list(&self) -> Result<Names, ProviderError> {
        let mut own = Vec::new();
        let mut others = Vec::new();
        let items = self.items().map_err(|not| {
            // Only a locked vault is asked for its state: another failure would be waited for a second time.
            let is_made = !matches!(not, Not::Outcome(Outcome::Locked, _))
                || !matches!(self.state(), Ok(Some(lock)) if password_that_makes(&lock).is_some());
            if is_made {
                not.error()
            } else {
                unavailable(NOT_MADE)
            }
        });
        for item in items? {
            let name = name_of(&item.id);
            // The login of an account is the account's, and is not listed among the secrets.
            if name_problem(&name).is_some() || !self.uses(&item) || crate::login::is_login(&item) {
                continue;
            }
            if is_own(&item) {
                own.push(name.into_owned());
                continue;
            }
            let title = item
                .title
                .filter(|title| !item.id.ends_with(title.as_str()));
            let summary = [title, item.username].into_iter().flatten();
            let summary: Vec<String> = summary.map(|text| plain(&text, MAX_TEXT)).collect();
            let summary = (!summary.is_empty()).then(|| summary.join(", "));
            others.push(Other::new(name, summary));
        }
        Ok(Names::new(own).with_others(others).of_vaults(self.marks()))
    }

    fn read(&self, item: &str, field: Option<&str>) -> Result<Held, Not> {
        let info = self.look(item)?;
        if !self.uses(&info) {
            return Err(bad_value(SESSION_HELD_BACK).into());
        }
        let reference = Reference::new(VAULT, info.id.as_str());
        let reference = match field {
            Some(field) => reference.and_then(|reference| reference.with_field(field)),
            None => reference,
        };
        let reference = reference.map_err(|error| bad_value(error.to_string()))?;
        let read = self.library.resolve(&reference, &caller(false))?;
        done(read.outcome.clone(), read.why.clone())?;
        let field = field_of(&read, &reference)?;
        if field.encoding.is_some() {
            return Err(bad_value("that field holds bytes, not text").into());
        }
        let mut held = Held::of(field.value.expose().as_str());
        // A program that shares its vaults says 0, good for this call alone, which the host would take for one that has ended.
        let ends = [field.expires_in, read.expires_in].into_iter().flatten();
        held.expires_in = ends.min().map(|seconds| seconds.max(1));
        Ok(held)
    }

    /// The field that answers for the item when none is named.
    fn main_field(&self, id: &str) -> Result<String, Not> {
        let reference = Reference::new(VAULT, id).map_err(|error| bad_value(error.to_string()))?;
        let read = self.library.resolve(&reference, &caller(false))?;
        done(read.outcome.clone(), read.why.clone())?;
        Ok(field_of(&read, &reference)?.name.clone())
    }

    fn state(&self) -> Result<Option<Standing>, ProviderError> {
        match self.library.state(VAULT, &caller(false)) {
            Err(Error::Fault {
                unsupported: true, ..
            }) => Ok(None),
            state => state.map(Some).map_err(|error| gone(&error)),
        }
    }

    /// Makes the vault with `password`, through the action it offers for that.
    fn make(&self, field: &str, password: &Secret<String>) -> Result<(), ProviderError> {
        let password = password
            .to_value()
            .map_err(|_| internal("the password could not be handed over"))?;
        let mut input = Map::new();
        input.set(field, password);
        let mut acting = Acting::default();
        acting.caller = caller(true);
        SET_UP.clone_into(&mut acting.action);
        acting.input = Some(Value::from(input));
        let acted = self
            .library
            .act(VAULT, acting, &caller(true))
            .map_err(|error| gone(&error))?;
        done(acted.outcome, acted.why).map_err(Not::error)
    }

    /// Whether the vault takes what it is given.
    fn takes(&self) -> Result<(), ProviderError> {
        let info = self.library.describe(VAULT, &caller(false));
        if info.map_err(|error| gone(&error))?.can_write {
            return Ok(());
        }
        Err(unsupported(
            "this vault is read and keeps nothing it is given",
        ))
    }
}

impl SecretProvider for GuacaraSecrets {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        Ok(self.info.clone())
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        self.list()
    }

    fn get(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        let (item, field) = parts(&request.name)?;
        match self.read(&item, field) {
            Ok(held) => Ok(held),
            Err(Not::Outcome(Outcome::Missing, _)) => Ok(Held::none()),
            Err(not) => Err(not.error()),
        }
    }

    fn put(
        &self,
        request: Keeping,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        self.takes()?;
        let (item, field) = parts(&request.name)?;
        if field.is_some() && !self.lets.others {
            return Err(bad_value(
                "a secret is kept as an item, not as one field: turn on change_others for this vault to change a field of an item",
            ));
        }
        let held = self.to_change(&item)?;
        let into = match (&held, field) {
            (None, Some(_)) => return Err(bad_value("the vault has no such item")),
            (Some(_), Some(field)) => field.to_owned(),
            (Some(held), None) if !is_own(held) => self.main_field(&held.id).map_err(Not::error)?,
            _ => VALUE.to_owned(),
        };
        let mut writing = Writing::default();
        writing.caller = caller(false);
        writing.item = Some(item.clone());
        let mut secret = Field::new(into, request.value.expose().as_str());
        if held.as_ref().is_none_or(is_own) {
            secret.kind = Some("password".to_owned());
        }
        writing.fields.push(secret);
        match held {
            Some(held) => writing.expect = held.revision,
            None => {
                writing.create_only = true;
                writing.title = Some(item.clone());
                writing.kind = Some(KIND.to_owned());
                writing.fields.push(mark());
            }
        }
        let written = self
            .library
            .write(VAULT, writing)
            .map_err(|error| gone(&error))?;
        done(written.outcome, written.why).map_err(Not::error)?;
        match written.item {
            Some(kept) if kept != item => Err(internal(
                "the vault kept the secret under a name of its own, so it is not found by this one",
            )),
            _ => Ok(()),
        }
    }

    fn forget(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        self.takes()?;
        let (item, field) = parts(&request.name)?;
        if field.is_some() {
            return Err(bad_value(
                "a secret is forgotten as an item, not as one field",
            ));
        }
        // An entry another program keeps in the same store is forgotten when it is asked for by its name.
        let held = match self.look(&item) {
            Ok(held) if held.foreign => Some(held),
            _ => self.to_change(&item)?,
        };
        let Some(held) = held else {
            return Ok(());
        };
        let mut removing = Removing::default();
        removing.caller = caller(false);
        removing.item = held.id;
        removing.expect = held.revision;
        let removed = self
            .library
            .remove(VAULT, removing)
            .map_err(|error| gone(&error))?;
        if removed.outcome == Outcome::Missing {
            return Ok(());
        }
        done(removed.outcome, removed.why).map_err(Not::error)
    }

    fn lock(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Lock, ProviderError> {
        let Some(lock) = self.state()? else {
            return Ok(Lock::unlocked());
        };
        if password_that_makes(&lock).is_some() {
            return Ok(Lock::not_made(NOT_MADE));
        }
        let why = lock.why.map(|why| plain(&why, MAX_TEXT));
        Ok(match lock.state {
            LockState::Unlocked => Lock::unlocked(),
            LockState::Locked => Lock::locked(
                why.unwrap_or_else(|| "the vault is locked".to_owned()),
                lock.takes_secret,
            ),
            _ => Lock::unavailable(why.unwrap_or_else(|| "the vault does not answer".to_owned())),
        })
    }

    // With a secret it is the vault's own; without one the system shows its window, which is waited for.
    fn unlock(
        &self,
        request: Unlocking,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        if let Some(password) = &request.secret
            && let Some(lock) = self.state()?
            && let Some(field) = password_that_makes(&lock)
        {
            return self.make(&field, password);
        }
        let mut unlocking = Opening::default();
        unlocking.caller = caller(request.secret.is_none());
        unlocking.secret = request.secret;
        let unlocked = self
            .library
            .unlock(VAULT, unlocking)
            .map_err(|error| gone(&error))?;
        match unlocked.outcome {
            Outcome::Done => Ok(()),
            Outcome::Refused => Err(bad_value(
                "that does not unlock the vault: it is still locked",
            )),
            outcome => Err(Not::Outcome(outcome, unlocked.why).error()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{name_of, parts};

    #[test]
    fn an_item_is_read_by_the_name_it_is_listed_by() {
        for id in [
            "mail", "half#50%", "#", "%", "%%23", "%23", "%25", "%2523", "%2525", "%2#", "a%20b",
            "%#%25",
        ] {
            let name = name_of(id);
            assert_eq!(
                parts(&name).expect("a name"),
                (id.to_owned(), None),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_that_is_read_as_itself_is_listed_as_it_is() {
        for name in ["mail", "a%20b", "100%", "accounts/ana@example.org"] {
            assert_eq!(parts(name).expect("a name").0, name);
            assert_eq!(name_of(name), name);
        }
    }
}
