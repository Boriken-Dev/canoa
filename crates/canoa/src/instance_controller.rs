//! The `instance_controller` kind: how the portal runs one person's host.
//!
//! The portal signs a person in and then needs a host that runs as that person. What starts it is a provider of this kind: the
//! machine's own service manager (the `system` provider of `canoa-host`), a container engine, a cluster, or an extension's. The
//! portal names none of them: it asks the provider to start, stop and describe the instance of one person, and reads where to
//! reach it from the answer.
//!
//! A person is named by a stable `key` and a `slot`, which names the instance's storage, so that a name that is reused never reaches
//! a former person's files. A provider that cannot do what a request asks (a storage mode, a way to map identities, a link) answers
//! `UNSUPPORTED` ([`unsupported`]) and says which; one that cannot be reached answers `GONE` ([`unavailable`]).
//!
//! Whether an instance may be stopped is the host's to say: [`Status::activity`] carries what the host reports it is doing, and the
//! portal asks the host itself when a provider has none to give ([`Activity::from_json`] reads the host's answer).
//!
//! The models are plain data, the same in every language.

use crate::reach::HostReach;
use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Schema, Status as Code, ToValue};

pub mod contract;
mod memory;

pub use memory::MemoryController;

/// The name of the `instance_controller` kind.
pub const KIND: &str = "instance_controller";

/// The versions of the `instance_controller` kind this host offers.
pub const KIND_VERSIONS: [&str; 1] = ["1"];

/// Where a person's files live.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[non_exhaustive]
pub enum Storage {
    /// A volume or the person's own home, which outlives the instance: only [`InstanceController::remove_storage`] deletes it.
    Persistent,
    /// What the instance has while it exists, and loses with it.
    Instance,
}

/// How the portal reaches a host.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[non_exhaustive]
pub enum LinkKind {
    /// Unix sockets in a folder the portal can reach.
    Socket,
    /// One TCP address, proved by a secret the controller hands both ends.
    Tcp,
}

/// What a controller can do with the identities of the people it runs.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Maps {
    /// A range of ids of the person's own, outside, for each person ([`Start::id_map`]).
    #[map(default)]
    pub per_person: bool,
    /// The person's root inside is an unprivileged id outside.
    #[map(default)]
    pub root: bool,
    /// One map for every person, set for the whole engine.
    #[map(default)]
    pub daemon_wide: bool,
}

/// What the person's identity has inside the instance.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[non_exhaustive]
pub enum Rights {
    /// The person's name on user id 0, with no `sudo`.
    RootAlias,
    /// An ordinary user with `sudo` and no password.
    Sudo,
}

/// What a controller is, from [`InstanceController::describe`]. The same on every call, and nothing is run.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct ControllerInfo {
    /// Its name for people.
    pub title: String,
    /// The storage modes it gives.
    pub storage: Vec<Storage>,
    /// What it does with identities.
    #[map(default)]
    pub maps: Maps,
    /// How it lets the portal reach a host.
    pub links: Vec<LinkKind>,
    /// A line for people on what it is or needs.
    pub detail: Option<String>,
}

impl ControllerInfo {
    /// A controller called `title` that gives `storage` and is reached over `links`.
    #[must_use]
    pub fn new(title: impl Into<String>, storage: Vec<Storage>, links: Vec<LinkKind>) -> Self {
        Self {
            title: title.into(),
            storage,
            maps: Maps::default(),
            links,
            detail: None,
        }
    }

    /// Why this description cannot be used, or `None` when it can: it has a title and at least one storage mode and one link.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if self.title.trim().is_empty() {
            return Some(String::from("an instance controller has no title"));
        }
        if self.storage.is_empty() {
            return Some(String::from("an instance controller gives no storage"));
        }
        self.links
            .is_empty()
            .then(|| String::from("an instance controller gives no link"))
    }
}

/// The person an instance is for.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Person {
    /// The stable id of the person: `uid:N` where the sign-in gave an id, else `name:NAME`.
    pub key: String,
    /// The sign-in's name, which the portal checked is a name an account can have.
    pub name: String,
    /// The number the portal gave the person; names the instance and its storage.
    pub slot: u32,
    /// What the person's identity has inside.
    pub rights: Rights,
}

impl Person {
    /// The person `name`, known as `key`, in `slot`, with root alias rights.
    #[must_use]
    pub fn new(key: impl Into<String>, name: impl Into<String>, slot: u32) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            slot,
            rights: Rights::RootAlias,
        }
    }

    /// The account id of a person the sign-in gave one (`uid:N`), or `None`.
    #[must_use]
    pub fn uid(&self) -> Option<u32> {
        self.key.strip_prefix("uid:")?.parse().ok()
    }
}

/// A slice of the outside ids, for one person's inside ids.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct IdMap {
    /// The first id inside.
    pub inner_start: u32,
    /// The id outside it stands for.
    pub outer_start: u64,
    /// How many ids.
    pub size: u32,
}

impl IdMap {
    /// The inside ids from `inner_start` stand for the `size` outside ids from `outer_start`.
    #[must_use]
    pub fn new(inner_start: u32, outer_start: u64, size: u32) -> Self {
        Self {
            inner_start,
            outer_start,
            size,
        }
    }
}

/// What one instance may use; `None` leaves a limit off.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Limits {
    /// Processor time, in thousandths of a processor.
    pub cpu_millis: Option<u32>,
    /// Memory, in bytes.
    pub memory_bytes: Option<u64>,
    /// Processes and threads.
    pub pids: Option<u32>,
}

/// The key that proves a `Tcp` link, as lower-case hexadecimal. It is never in a log or in `Debug`.
#[derive(ToValue, FromValue, Schema, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct LinkSecret {
    /// The key.
    pub hex: String,
}

impl LinkSecret {
    /// The key `hex`.
    #[must_use]
    pub fn new(hex: impl Into<String>) -> Self {
        Self { hex: hex.into() }
    }
}

impl core::fmt::Debug for LinkSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("LinkSecret(..)")
    }
}

/// What to start.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Start {
    /// Whose instance.
    pub person: Person,
    /// The person's ids, when the controller maps them.
    pub id_map: Option<IdMap>,
    /// Where their files live.
    pub storage: Storage,
    /// How much room the storage has, where it has a size.
    pub storage_bytes: Option<u64>,
    /// What the instance may use.
    #[map(default)]
    pub limits: Limits,
    /// The key of a `Tcp` link, which the controller hands the host.
    pub secret: Option<LinkSecret>,
    /// How long the host reports idle before it ends itself; the controller passes it as `--portal-idle`.
    pub idle_seconds: u64,
}

impl Start {
    /// A start of `person`'s instance with persistent storage, no limits and an hour of idleness allowed.
    #[must_use]
    pub fn new(person: Person) -> Self {
        Self {
            person,
            id_map: None,
            storage: Storage::Persistent,
            storage_bytes: None,
            limits: Limits::default(),
            secret: None,
            idle_seconds: 3600,
        }
    }
}

/// Where to reach a started host.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Link {
    /// A folder holding the host's sockets. `maker_uid` is the id the portal sees them made by: the portal turns away a socket
    /// made by another.
    Socket {
        /// The folder.
        dir: String,
        /// The user id of the host's process, as the system tells the portal.
        maker_uid: u32,
    },
    /// An address that speaks the link's proof.
    Tcp {
        /// The host name or address.
        address: String,
        /// The port.
        port: u16,
    },
}

/// What [`InstanceController::start`] did.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Started {
    /// Where the host is reached.
    pub link: Link,
}

impl Started {
    /// A start that left the host at `link`.
    #[must_use]
    pub fn at(link: Link) -> Self {
        Self { link }
    }
}

/// What to stop.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Stop {
    /// Whose instance: [`Person::key`].
    pub person_key: String,
    /// The sign-in's name, as [`Person::name`]: what a system names its units by.
    pub name: String,
    /// The person's slot.
    pub slot: u32,
    /// How long the instance has to end before it is made to.
    pub grace_seconds: u32,
}

impl Stop {
    /// A stop of the instance of `person_key`, called `name`, in `slot`, given ten seconds.
    #[must_use]
    pub fn of(person_key: impl Into<String>, name: impl Into<String>, slot: u32) -> Self {
        Self {
            person_key: person_key.into(),
            name: name.into(),
            slot,
            grace_seconds: 10,
        }
    }
}

/// Whose instance [`InstanceController::status`] is asked about.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct StatusOf {
    /// [`Person::key`].
    pub person_key: String,
    /// The sign-in's name, as [`Person::name`].
    pub name: String,
    /// The person's slot.
    pub slot: u32,
}

impl StatusOf {
    /// The instance of `person_key`, called `name`, in `slot`.
    #[must_use]
    pub fn of(person_key: impl Into<String>, name: impl Into<String>, slot: u32) -> Self {
        Self {
            person_key: person_key.into(),
            name: name.into(),
            slot,
        }
    }
}

/// Whose storage [`InstanceController::remove_storage`] deletes.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct RemoveStorage {
    /// [`Person::key`].
    pub person_key: String,
    /// The sign-in's name, as [`Person::name`].
    pub name: String,
    /// The person's slot.
    pub slot: u32,
}

impl RemoveStorage {
    /// The storage of `person_key`, called `name`, in `slot`.
    #[must_use]
    pub fn of(person_key: impl Into<String>, name: impl Into<String>, slot: u32) -> Self {
        Self {
            person_key: person_key.into(),
            name: name.into(),
            slot,
        }
    }
}

/// What state an instance is in.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum State {
    /// There is none.
    Absent,
    /// It is being made.
    Starting,
    /// It runs.
    Running,
    /// It is ending.
    Stopping,
    /// It ended and is still there.
    Exited {
        /// Its exit status, when it has one.
        code: Option<i32>,
    },
    /// It could not run.
    Failed,
}

/// What a person's storage is.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct StorageState {
    /// Which mode.
    pub kind: Storage,
    /// Whether it exists now.
    pub exists: bool,
    /// How much it holds, when the controller can say.
    pub bytes: Option<u64>,
}

impl StorageState {
    /// Storage of `kind`, there or not.
    #[must_use]
    pub fn new(kind: Storage, exists: bool) -> Self {
        Self {
            kind,
            exists,
            bytes: None,
        }
    }
}

/// One thing that keeps a host busy.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Reason {
    /// What kind of thing: `turn`, `terminal`, `program`, `session`, `service`, `connection` or `awake`.
    pub kind: String,
    /// How many of them.
    pub count: u32,
    /// The name of an entry or service, never a prompt, a path or an output.
    pub detail: Option<String>,
}

impl Reason {
    /// `count` things of `kind`.
    #[must_use]
    pub fn new(kind: impl Into<String>, count: u32) -> Self {
        Self {
            kind: kind.into(),
            count,
            detail: None,
        }
    }
}

/// What a host says it is doing: busy while anything holds it, and idle for as long as nothing has.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Activity {
    /// Whether anything holds the host.
    pub busy: bool,
    /// Milliseconds since the last thing let go; 0 while busy.
    pub idle_ms: u64,
    /// What holds it.
    #[map(default)]
    pub reasons: Vec<Reason>,
}

impl Activity {
    /// A host that has been idle for `idle_ms`.
    #[must_use]
    pub fn idle(idle_ms: u64) -> Self {
        Self {
            busy: false,
            idle_ms,
            reasons: Vec::new(),
        }
    }

    /// A host held by `reasons`.
    #[must_use]
    pub fn busy(reasons: Vec<Reason>) -> Self {
        Self {
            busy: true,
            idle_ms: 0,
            reasons,
        }
    }
}

/// An instance's state and what the controller knows of it.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Status {
    /// What state it is in.
    pub state: State,
    /// When it entered it, in seconds since the Unix epoch.
    pub since_unix: Option<i64>,
    /// Where its host is reached, while it runs.
    pub link: Option<Link>,
    /// The key of its `Tcp` link, for a portal that started again and has lost it.
    pub secret: Option<LinkSecret>,
    /// What the host says it is doing, when the controller can read it: the portal asks the host when it cannot.
    pub activity: Option<Activity>,
    /// The person's storage.
    pub storage: Option<StorageState>,
    /// Words for people.
    pub detail: Option<String>,
}

impl Status {
    /// An instance in `state` and nothing else known.
    #[must_use]
    pub fn of(state: State) -> Self {
        Self {
            state,
            since_unix: None,
            link: None,
            secret: None,
            activity: None,
            storage: None,
            detail: None,
        }
    }
}

/// One instance a controller made, from [`InstanceController::list`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Listed {
    /// [`Person::key`].
    pub person_key: String,
    /// The sign-in's name.
    pub name: String,
    /// The person's slot.
    pub slot: u32,
    /// Its state.
    pub state: State,
    /// Its storage.
    pub storage: StorageState,
}

impl Listed {
    /// The instance of `person_key`, called `name`, in `slot`.
    #[must_use]
    pub fn new(
        person_key: impl Into<String>,
        name: impl Into<String>,
        slot: u32,
        state: State,
        storage: StorageState,
    ) -> Self {
        Self {
            person_key: person_key.into(),
            name: name.into(),
            slot,
            state,
            storage,
        }
    }
}

/// How the portal runs one person's host. One instance is one configuration of one provider.
///
/// Every method is required; a provider with nothing to answer says `UNSUPPORTED`. The portal calls a method for one person at a
/// time, with names its own sign-in checked, and ends a call that takes too long. Every slot takes `&self`.
#[coqui_acp_api::guatiao::kind(name = "instance_controller", crate = ::coqui_acp_api::guatiao)]
pub trait InstanceController: Send + Sync {
    /// What it is and does. The same on every call, and nothing is run.
    fn describe(&self) -> Result<ControllerInfo, ProviderError>;

    /// Makes the person's instance or starts it, and ends well when it runs. A start that fails midway removes what it made and
    /// keeps the person's storage.
    fn start(&self, request: Start, reach: &dyn HostReach) -> Result<Started, ProviderError>;

    /// Ends the person's instance, and ends well when there is none. Never removes storage.
    fn stop(&self, request: Stop, reach: &dyn HostReach) -> Result<(), ProviderError>;

    /// The state of the person's instance.
    fn status(&self, request: StatusOf, reach: &dyn HostReach) -> Result<Status, ProviderError>;

    /// Every instance the controller made, running or not.
    fn list(&self, reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError>;

    /// Deletes the person's volume or claim. Refused while an instance runs; `NOT_FOUND` when there is none, which the portal
    /// takes as done.
    fn remove_storage(
        &self,
        request: RemoveStorage,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError>;
}

/// `UNSUPPORTED`: the controller does not do what was asked.
#[must_use]
pub fn unsupported(why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(Code::GUATIAO_ERR_UNSUPPORTED, why.as_ref())
}

/// `GONE`: the engine or the system the controller runs through cannot be reached.
#[must_use]
pub fn unavailable(why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(Code::GUATIAO_ERR_GONE, why.as_ref())
}

/// `NOT_FOUND`: there is nothing of the person's to act on.
#[must_use]
pub fn not_found(why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(Code::GUATIAO_ERR_NOT_FOUND, why.as_ref())
}

/// `BAD_VALUE`: a name, limit or request that cannot be built.
#[must_use]
pub fn bad_value(why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(Code::GUATIAO_ERR_BAD_VALUE, why.as_ref())
}

/// `INTERNAL`: the controller failed.
#[must_use]
pub fn internal(why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(Code::GUATIAO_ERR_INTERNAL, why.as_ref())
}

/// The longest answer the host's `activity` request is read for.
pub const MAX_ACTIVITY_BYTES: usize = 64 * 1024;

impl Activity {
    /// The line a host answers `{"op":"activity"}` with.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        let reasons: Vec<serde_json::Value> = self
            .reasons
            .iter()
            .map(|reason| {
                let mut line = serde_json::json!({"kind": reason.kind, "count": reason.count});
                if let Some(detail) = &reason.detail {
                    line["detail"] = serde_json::Value::from(detail.as_str());
                }
                line
            })
            .collect();
        serde_json::json!({"busy": self.busy, "idle_ms": self.idle_ms, "reasons": reasons})
    }

    /// Reads a host's answer to `{"op":"activity"}`, or `None` when it is not one (a host that does not know the request answers
    /// `{"error": ...}`).
    #[must_use]
    pub fn from_json(answer: &serde_json::Value) -> Option<Self> {
        let busy = answer.get("busy")?.as_bool()?;
        let idle_ms = answer.get("idle_ms")?.as_u64()?;
        let reasons = answer
            .get("reasons")
            .and_then(serde_json::Value::as_array)
            .map(|reasons| {
                reasons
                    .iter()
                    .filter_map(|reason| {
                        Some(Reason {
                            kind: reason.get("kind")?.as_str()?.to_owned(),
                            count: u32::try_from(reason.get("count")?.as_u64()?).ok()?,
                            detail: reason
                                .get("detail")
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_owned),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            busy,
            idle_ms,
            reasons,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_needs_a_title_a_storage_mode_and_a_link() {
        let ok = ControllerInfo::new(
            "t",
            alloc::vec![Storage::Persistent],
            alloc::vec![LinkKind::Socket],
        );
        assert_eq!(ok.problem(), None);
        let mut no_title = ok.clone();
        no_title.title = " ".into();
        assert!(no_title.problem().is_some());
        let mut no_storage = ok.clone();
        no_storage.storage.clear();
        assert!(no_storage.problem().is_some());
        let mut no_link = ok;
        no_link.links.clear();
        assert!(no_link.problem().is_some());
    }

    #[test]
    fn a_secret_is_never_printed() {
        let mut start = Start::new(Person::new("uid:1", "a", 1));
        start.secret = Some(LinkSecret::new("deadbeef"));
        assert!(!alloc::format!("{start:?}").contains("deadbeef"));
    }

    #[test]
    fn the_account_id_of_a_person_comes_from_a_key_that_has_one() {
        assert_eq!(Person::new("uid:1001", "a", 1).uid(), Some(1001));
        assert_eq!(Person::new("name:a", "a", 1).uid(), None);
        assert_eq!(Person::new("uid:x", "a", 1).uid(), None);
    }

    #[test]
    fn an_activity_is_read_back_from_the_line_a_host_writes() {
        let mut turn = Reason::new("turn", 1);
        turn.detail = Some("Claude".into());
        let busy = Activity::busy(alloc::vec![Reason::new("terminal", 2), turn]);
        assert_eq!(Activity::from_json(&busy.to_json()), Some(busy));
        let idle = Activity::idle(1500);
        assert_eq!(Activity::from_json(&idle.to_json()), Some(idle));
        assert_eq!(
            Activity::from_json(&serde_json::json!({"error": "not an operation"})),
            None
        );
    }
}
