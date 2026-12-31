//! The login of an account as an item of a vault, in the form Guácara's API writes down for every program ("The login of an
//! account"), and the vault's holds and watches for it.

use core::time::Duration;
use std::collections::BTreeMap;

use canoa::brand::PROGRAM;
use guacara::Error;
use guacara::guacara_api::hold::{Held, Holding, Known, News, Watching};
use guacara::guacara_api::model::{EXPIRES_AT, USERNAME, USES_AT_ONCE};
use guacara::guacara_api::question::{MAX_TEXT, plain};
use guacara::guacara_api::{Caller, Field, ItemInfo, Outcome, Reading, Removing, Writing};
use guatiao::Secret;

use crate::GuacaraSecrets;
use crate::vault::{KIND, Not, VAULT, caller, mark};

/// Which way of signing in it is, in the word of the program that signs in.
const LOGIN_KIND: &str = "login_kind";
/// What only a person can do about it, when there is something.
const STATE: &str = "state";
const NEEDS_SIGN_IN: &str = "needs_sign_in";
/// What says of a login what it is, and is none of its parts.
const TOLD: [&str; 5] = [LOGIN_KIND, EXPIRES_AT, STATE, USERNAME, USES_AT_ONCE];
/// The kind of an item that holds a login, and of one that holds anything else the host keeps.
const LOGIN: &str = "login";
/// How often a read is begun again because the item was changed between two calls.
const TRIES: usize = 5;

/// A login as a vault keeps it.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct Login {
    /// The vault's word for this state of the item; empty for one that was not read.
    pub revision: String,
    /// The item's name for people.
    pub title: Option<String>,
    /// Which way of signing in it is, in the word of the program that signs in; none for what is no login, which is then an item
    /// the host made like any other secret it keeps.
    pub kind: Option<String>,
    /// When it stops being good, in RFC 3339 and UTC.
    pub expires_at: Option<String>,
    /// Only a person can make it good again.
    pub needs_sign_in: bool,
    /// The account's name at the service.
    pub username: Option<String>,
    /// How many may use it at once; any number when absent.
    pub uses_at_once: Option<u64>,
    /// Each part of the login, by the name the program that signs in gives it.
    pub parts: BTreeMap<String, Secret<String>>,
}

impl core::fmt::Debug for Login {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Login")
            .field("revision", &self.revision)
            .field("kind", &self.kind)
            .field("parts", &self.parts.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// Why a vault did not do what was asked with a login. No text of it holds a value.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Trouble {
    /// The vault is locked.
    Locked(String),
    /// The vault does not answer now, or is not on this computer.
    Unreachable(String),
    /// Somebody else holds the item.
    Waiting(String),
    /// The item is not at the revision named, or the hold named has ended.
    Conflict,
    /// Anything else.
    Failed(String),
}

impl core::fmt::Display for Trouble {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Locked(why) | Self::Unreachable(why) | Self::Waiting(why) | Self::Failed(why) => {
                f.write_str(why)
            }
            Self::Conflict => f.write_str("the item was changed meanwhile"),
        }
    }
}

impl core::error::Error for Trouble {}

impl Trouble {
    fn of(outcome: Outcome, why: Option<String>) -> Self {
        let kind: fn(String) -> Self = match outcome {
            Outcome::Conflict => return Self::Conflict,
            Outcome::Locked => Self::Locked,
            Outcome::Unreachable | Outcome::Unavailable => Self::Unreachable,
            Outcome::Waiting => Self::Waiting,
            _ => Self::Failed,
        };
        kind(Not::Outcome(outcome, why).error().message().to_owned())
    }
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        Self::Unreachable(plain(&error.to_string(), MAX_TEXT))
    }
}

impl From<Not> for Trouble {
    fn from(not: Not) -> Self {
        match not {
            Not::Outcome(outcome, why) => Self::of(outcome, why),
            Not::Failed(error) => Self::Unreachable(error.message().to_owned()),
        }
    }
}

fn done(outcome: Outcome, why: Option<String>) -> Result<(), Trouble> {
    if outcome.is_done() {
        Ok(())
    } else {
        Err(Trouble::of(outcome, why))
    }
}

/// `caller` for a call that nobody waits at.
fn asks(purpose: &str) -> Caller {
    let mut caller = caller(false);
    caller.purpose = Some(purpose.to_owned());
    caller
}

/// Whether the item's field `name` says what the login is.
fn is_told(name: &str, public: bool) -> bool {
    public && TOLD.contains(&name)
}

/// Whether the item says it is the login of an account.
pub(crate) fn is_login(item: &ItemInfo) -> bool {
    let mut fields = item.fields.iter();
    fields.any(|field| field.public && field.name == LOGIN_KIND)
}

fn public(name: &str, value: impl Into<String>) -> Field {
    let value: String = value.into();
    let mut field = Field::new(name, value);
    field.public = true;
    field.kind = Some("text".to_owned());
    field
}

impl Login {
    /// The login in `fields`, which are all of `item`.
    fn read(item: ItemInfo, fields: Vec<Field>, revision: String) -> Result<Self, Trouble> {
        let mut login = Self {
            revision,
            title: item.title,
            ..Self::default()
        };
        for field in fields {
            let value = field.value.expose().as_str();
            if !is_told(&field.name, field.public) {
                if field.encoding.is_some() {
                    return Err(Trouble::Failed(format!(
                        "the part {} of this login holds bytes, not text",
                        plain(&field.name, MAX_TEXT)
                    )));
                }
                // A program's own mark on an item is no part of a login.
                if !(field.public && field.name == PROGRAM) {
                    login.parts.insert(field.name, field.value);
                }
                continue;
            }
            let value = value.to_owned();
            match field.name.as_str() {
                LOGIN_KIND => login.kind = Some(value),
                EXPIRES_AT => login.expires_at = Some(value),
                STATE => login.needs_sign_in = value == NEEDS_SIGN_IN,
                USERNAME => login.username = Some(value),
                _ => login.uses_at_once = value.parse().ok(),
            }
        }
        Ok(login)
    }

    /// Every field of the item that keeps it.
    fn fields(&self) -> Vec<Field> {
        let mut fields: Vec<Field> = self
            .parts
            .iter()
            .map(|(name, value)| {
                let mut field = Field::new(name.as_str(), value.expose().as_str());
                if name.ends_with("_file") {
                    field.kind = Some("file".to_owned());
                }
                field
            })
            .collect();
        let state = self.needs_sign_in.then(|| NEEDS_SIGN_IN.to_owned());
        let uses = self.uses_at_once.map(|uses| uses.to_string());
        let told = [
            (LOGIN_KIND, self.kind.clone()),
            (EXPIRES_AT, self.expires_at.clone()),
            (STATE, state),
            (USERNAME, self.username.clone()),
            (USES_AT_ONCE, uses),
        ];
        for (name, value) in told {
            // A part of the same name is the program's, and is what a renewal needs.
            if let Some(value) = value.filter(|_| !self.parts.contains_key(name)) {
                fields.push(public(name, value));
            }
        }
        fields
    }
}

impl GuacaraSecrets {
    /// The login the item `item` keeps; `None` when the vault has no such item.
    ///
    /// # Errors
    ///
    /// Why the vault did not say.
    pub fn login(&self, item: &str) -> Result<Option<Login>, Trouble> {
        for _ in 0..TRIES {
            let info = match self.look(item) {
                Ok(info) => info,
                Err(Not::Outcome(Outcome::Missing, _)) => return Ok(None),
                Err(not) => return Err(not.into()),
            };
            let mut reading = Reading::default();
            reading.item.clone_from(&info.id);
            reading.fields = info.fields.iter().map(|field| field.name.clone()).collect();
            reading.caller = asks("use the login of an account");
            let read = self.library().read(VAULT, reading)?;
            if read.outcome == Outcome::Missing {
                return Ok(None);
            }
            done(read.outcome, read.why)?;
            // The names were of another state of the item.
            if read.revision != info.revision {
                continue;
            }
            let revision = read.revision.unwrap_or_default();
            return Login::read(info, read.fields, revision).map(Some);
        }
        Err(Trouble::Conflict)
    }

    /// Keeps `login` as the item `item`, every field at once, in place of the state `login.revision` names, or as a new item when
    /// that is empty. `hold` is the hold to renew it, when there is one. Answers the item's new revision.
    ///
    /// # Errors
    ///
    /// [`Trouble::Conflict`] when the item is at another revision (a new one: when it is there), and why else it was not kept.
    pub fn keep_login(
        &self,
        item: &str,
        login: &Login,
        hold: Option<&Secret<String>>,
    ) -> Result<String, Trouble> {
        let mut writing = Writing::default();
        writing.item = Some(item.to_owned());
        writing.caller = asks("keep the login of an account");
        writing.hold = hold.cloned();
        writing.fields = login.fields();
        if login.revision.is_empty() {
            writing.create_only = true;
            let kind = if login.kind.is_some() { LOGIN } else { KIND };
            writing.kind = Some(kind.to_owned());
            if login.kind.is_none() {
                writing.fields.push(mark());
            }
            writing.title.clone_from(&login.title);
            writing.hosts = Some(Vec::new());
        } else {
            let held = match self.look(item) {
                Ok(held) => held,
                Err(Not::Outcome(Outcome::Missing, _)) => return Err(Trouble::Conflict),
                Err(not) => return Err(not.into()),
            };
            if held.revision.as_deref() != Some(login.revision.as_str()) {
                return Err(Trouble::Conflict);
            }
            let kept = |name: &str| writing.fields.iter().any(|field| field.name == name);
            let gone = held.fields.into_iter().map(|field| field.name);
            writing.drop = gone.filter(|name| name != PROGRAM && !kept(name)).collect();
            writing.expect = Some(login.revision.clone());
        }
        let written = self.library().write(VAULT, writing)?;
        done(written.outcome, written.why)?;
        if written.item.as_deref().is_some_and(|kept| kept != item) {
            return Err(Trouble::Failed(
                "the vault kept the login under a name of its own, so it is not found by this one"
                    .to_owned(),
            ));
        }
        written.revision.ok_or_else(|| {
            Trouble::Failed("the vault does not say which state an item is in".to_owned())
        })
    }

    /// Takes the login `item` away; not having it is no error.
    ///
    /// # Errors
    ///
    /// Why it is still there.
    pub fn forget_login(&self, item: &str, hold: Option<&Secret<String>>) -> Result<(), Trouble> {
        let mut removing = Removing::default();
        removing.item = item.to_owned();
        removing.caller = asks("forget the login of an account");
        removing.hold = hold.cloned();
        let removed = self.library().remove(VAULT, removing)?;
        if removed.outcome == Outcome::Missing {
            return Ok(());
        }
        done(removed.outcome, removed.why)
    }

    /// Whether the vault keeps who uses an item and who renews it.
    #[must_use]
    pub fn can_hold(&self) -> bool {
        self.library()
            .describe(VAULT, &caller(false))
            .is_ok_and(|info| info.can_hold)
    }

    /// Takes, extends, ends or sees the holds of an item, asked again for `wait` while somebody else has it. What is taken is an
    /// answer: look at [`Held::outcome`] for `Waiting`, `Missing` and `Conflict`.
    ///
    /// # Errors
    ///
    /// The vault is locked, does not answer or failed.
    pub fn hold(&self, mut holding: Holding, wait: Duration) -> Result<Held, Trouble> {
        holding.caller = asks("hold the login of an account");
        let held = self.library().hold(VAULT, &holding, wait)?;
        match held.outcome {
            Outcome::Done | Outcome::Waiting | Outcome::Missing | Outcome::Conflict => Ok(held),
            outcome => Err(Trouble::of(outcome, held.why)),
        }
    }

    /// Waits for at most `wait` until one of `items` is at another revision than the one known, and tells which.
    ///
    /// # Errors
    ///
    /// The vault is locked, does not answer or failed: at once, so wait before asking again.
    pub fn watch(&self, items: Vec<Known>, wait: Duration) -> Result<Vec<News>, Trouble> {
        let mut watching = Watching::default();
        watching.items = items;
        watching.wait_ms = Some(u64::try_from(wait.as_millis()).unwrap_or(u64::MAX));
        watching.caller = asks("follow the login of an account");
        let watched = self.library().watch(VAULT, watching)?;
        done(watched.outcome, watched.why)?;
        Ok(watched.news)
    }
}
