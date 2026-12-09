//! The parameters and the rows of the `portal/*` methods, and the typed forms of the portal's own keys the Portal page edits.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the control channel is std's"
)]

use std::collections::BTreeMap;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue, Value as Given};
use serde::{Deserialize, Serialize};

use crate::forms::Doc;

/// What `portal/stop` and `portal/remove` take.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct NameParams {
    /// The person, by name, as `portal/instances` lists it.
    pub name: String,
}

/// What `portal/settings_set` takes: the whole of each form it names, which replaces what the file holds for that form's keys.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct SetParams {
    /// The portal's own keys the page edits.
    pub portal: Option<PortalForm>,
    /// The keys of `[portal.instances]` the page edits.
    pub instances: Option<InstancesForm>,
    /// The controller's own settings, `[portal.instances.settings]`, whole.
    pub settings: Option<BTreeMap<String, Given>>,
}

/// How a person's files are kept (`[portal.instances] storage`).
#[derive(ToValue, FromValue, Schema, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub(super) enum StorageChoice {
    /// A volume that outlives the instance.
    Persistent,
    /// What the instance has while it exists.
    Instance,
}

/// What the portal does when a controller cannot give each person ids of their own (`[portal.instances] map`).
#[derive(ToValue, FromValue, Schema, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub(super) enum MapChoice {
    /// Ask for a slice for each person, and let the controller refuse the start when it cannot map it.
    Required,
    /// Ask only when the controller says it can.
    WhenPossible,
    /// Ask for none.
    Never,
}

/// What a person has inside a container (`[portal.instances] rights`).
#[derive(ToValue, FromValue, Schema, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub(super) enum RightsChoice {
    /// Their name on user id 0, with no `sudo`.
    RootAlias,
    /// An ordinary user with `sudo` and no password.
    Sudo,
}

/// The keys of `[portal.instances]` the page edits; a key left out is taken out of the file, so its default applies.
#[derive(ToValue, FromValue, Schema, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(super) struct InstancesForm {
    /// The provider that starts and stops each person's host: `system`, or the id of a controller a library provides.
    pub controller: String,
    /// The Guatiao library that provides a controller that is not built in: an absolute path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// Where a person's files live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<StorageChoice>,
    /// How much room the storage has, in bytes, where it has a size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_bytes: Option<u64>,
    /// What to do when a controller cannot give each person ids of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<MapChoice>,
    /// What a person has inside a container.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<RightsChoice>,
    /// The processor time one instance may use, in thousandths of a processor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_millis: Option<u32>,
    /// The memory one instance may use, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    /// The processes and threads one instance may have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pids: Option<u32>,
}

/// The keys of `[portal]` that say how long and how many hosts the portal runs; a key left out is taken out of the file.
#[derive(
    ToValue, FromValue, Schema, Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq,
)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(super) struct PortalForm {
    /// How long a person's host may sit with nothing using it before the portal stops it, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_seconds: Option<u64>,
    /// How long the portal waits for a host it started to answer, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_seconds: Option<u64>,
    /// How many hosts run at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_hosts: Option<u64>,
    /// How many channels one person may hold open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_relays_per_user: Option<u64>,
}

/// One thing that holds a person's host.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct Held {
    pub kind: String,
    pub count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One person's instance, as `portal/instances` lists it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct InstanceRow {
    /// The person's key, `uid:N` or `name:NAME`.
    pub person: String,
    /// The sign-in's name.
    pub name: String,
    /// The person's slot.
    pub slot: u32,
    /// `absent`, `starting`, `running`, `stopping`, `exited`, `failed` or `unknown`.
    pub state: String,
    /// How an `exited` instance ended, when the controller says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Whether the person has storage the controller keeps.
    pub storage: bool,
    /// How much of it there is, when the controller says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_bytes: Option<u64>,
    /// Whether the host says anything holds it, for an instance that runs and can say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<bool>,
    /// How long nothing has held it, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_seconds: Option<u64>,
    /// What holds it.
    pub holds: Vec<Held>,
    /// When it entered its state, in seconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// What the controller says of it, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The controller `[portal.instances]` names.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct ControllerRow {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The storage modes it gives.
    pub storage: Vec<String>,
    /// How it lets the portal reach a host.
    pub links: Vec<String>,
}

/// What one instance may use, from `[portal.instances]`.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct LimitsRow {
    pub cpu_millis: u32,
    pub memory_bytes: u64,
    pub pids: u32,
}

/// `portal/instances`.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct InstancesAnswer {
    /// Whether any file the portal reads holds a `[portal]` table.
    pub configured: bool,
    /// The controller, when the portal's settings name one that could be built.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller: Option<ControllerRow>,
    pub limits: LimitsRow,
    pub instances: Vec<InstanceRow>,
    /// Why the settings or the controller could not be used, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// `portal/stop`.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct Stopped {
    pub stopped: String,
}

/// `portal/remove`.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct Removed {
    pub removed: String,
    /// Whether the person's storage was there and is gone.
    pub storage: bool,
}

/// A form of the portal's keys: what describes it and what the file holds.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub(super) struct FormRow<T: Serialize> {
    pub schema: Doc,
    pub values: T,
}

/// A controller the portal can name, and the form of the settings it takes.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub(super) struct KindRow {
    pub id: String,
    pub schema: Doc,
}

/// `portal/settings`.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub(super) struct SettingsAnswer {
    pub configured: bool,
    /// The file a change is written to.
    pub file: String,
    pub portal: FormRow<PortalForm>,
    pub instances: FormRow<InstancesForm>,
    /// The controllers the portal can name, by id.
    pub controllers: Vec<KindRow>,
    /// `[portal.instances.settings]`, as the file holds it.
    pub settings: serde_json::Map<String, serde_json::Value>,
    /// Why the settings could not be checked, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// `portal/settings_set`.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct Saved {
    pub saved: bool,
    pub file: String,
    /// The portal reads its settings when it starts.
    pub restart: bool,
}
