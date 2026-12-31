//! The parameters and the rows of the `accounts/*` methods and of `usage/read`.

use std::collections::BTreeMap;

use coqui_acp_api::guatiao::{FromValue, Value as Guatiao};
use coqui_acp_api::{AccountKindInfo, LoginMethodInfo, UsageReport};
use serde::Serialize;

use super::typed_wire::Typed;

/// What `accounts/catalog` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Serialize))]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct CatalogParams {
    /// The account provider whose kinds and ways to sign in are asked for.
    pub provider: String,
}

/// What `accounts/remove` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct RemoveParams {
    /// The account to remove.
    pub name: String,
}

/// What `accounts/offer` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct OfferParams {
    /// The agent entry that is offered the accounts.
    pub entry: String,
    /// The accounts and pools, by name, the entry offers.
    pub accounts: Vec<String>,
    /// The agent to make the entry for when canoa.cfg has none by that name.
    pub harness: Option<String>,
}

/// What `accounts/add` takes.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct AddParams {
    /// The name the account is kept under.
    pub name: String,
    /// The account provider that signs in.
    pub provider: String,
    /// The provider's way to sign in.
    pub method: String,
    /// What the way's form asks for, by member.
    pub inputs: Option<BTreeMap<String, Guatiao>>,
}

/// What `accounts/login` takes.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct LoginParams {
    /// The account that signs in again.
    pub name: String,
    /// The way to sign in; the account's own when absent.
    pub method: Option<String>,
    /// What the way's form asks for, by member.
    pub inputs: Option<BTreeMap<String, Guatiao>>,
}

/// What `usage/read` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct UsageParams {
    /// The account's name.
    pub account: String,
    /// Whose `local` login is read; any other account's agent is its own.
    pub harness: Option<String>,
    /// Read the provider again even when an answer less than a minute old is held.
    pub refresh: Option<bool>,
}

/// A way an account provider signs in, as `accounts/providers` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct LoginRow {
    pub id: String,
    pub title: String,
    pub produces: String,
}

/// A kind of account a provider makes, as `accounts/providers` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct KindRow {
    pub id: String,
    pub title: String,
    pub types: Vec<String>,
}

/// An account provider this host carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct ProviderRow {
    pub id: String,
    pub title: String,
    pub description: String,
    /// The agent it belongs to; `null` for a maker, which no agent owns.
    pub harness: Option<String>,
    pub kinds: Vec<KindRow>,
    pub logins: Vec<LoginRow>,
    /// The kinds that report usage.
    pub usage: Vec<String>,
    pub local: bool,
}

/// What `accounts/providers` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Providers {
    pub providers: Vec<ProviderRow>,
}

/// What `accounts/catalog` answers: the provider's kinds and ways to sign in, as the provider's kind describes them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct Catalog {
    pub provider: String,
    pub kinds: Vec<Typed<AccountKindInfo>>,
    pub logins: Vec<CatalogLogin>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct CatalogLogin {
    #[serde(flatten)]
    pub method: Typed<LoginMethodInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_program: Option<String>,
}

/// What `accounts/list` answers.
#[derive(Serialize)]
pub(super) struct Listed<'a> {
    pub accounts: &'a [crate::accounts::commands::Row],
    /// The entries of `[secrets.providers]` that can keep an account's login.
    pub vaults: Vec<String>,
}

/// What `accounts/remove` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Removed {
    pub removed: bool,
}

/// An account of a pool an entry offers, and whether the entry offers it by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PoolAccount {
    pub name: String,
    pub listed: bool,
}

/// A pool an entry offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct EntryPoolRow {
    pub name: String,
    pub standard: String,
    pub automatic: bool,
    pub listed: bool,
    pub accounts: Vec<PoolAccount>,
}

/// An entry that runs an agent's account provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct EntryRow {
    pub name: String,
    pub harness: String,
    pub accounts: Vec<String>,
    /// Whether a connection that holds no grant for accounts may use it.
    pub open: bool,
    pub accepts: Vec<String>,
    pub usable: Vec<String>,
    pub pools: Vec<EntryPoolRow>,
}

/// What `accounts/entries` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Entries {
    pub entries: Vec<EntryRow>,
}

/// What `accounts/offer` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Offered<'a> {
    pub entry: &'a str,
    pub accounts: &'a [String],
    /// Whether the host has to start again to serve the entry, which it does not yet.
    pub restart: bool,
}

/// What `accounts/add` and `accounts/login` answer.
#[derive(Serialize)]
pub(super) struct Signed<'a> {
    pub account: &'a crate::accounts::commands::Added,
}

/// The page a sign-in asks the person to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct OpenPage {
    pub url: String,
    pub user_code: Option<String>,
    pub expires_ms: Option<u64>,
}

/// What `accounts/progress` carries: a line the sign-in says, or the page it asks the person to open.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct Progress<'a> {
    /// The request the progress belongs to, as the application sent it.
    pub id: &'a serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub say: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_url: Option<OpenPage>,
}

/// A notification of the control channel.
#[derive(Serialize)]
pub(super) struct Notice<'a, P> {
    pub jsonrpc: &'static str,
    pub method: &'a str,
    pub params: P,
}

/// Who an account is, when its agent's own reader says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Details {
    pub label: Option<String>,
    pub plan: Option<String>,
}

/// What `usage/read` lists for an account: the provider's report, who the account is when the agent says, and the provider.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct UsageRow {
    #[serde(flatten)]
    pub report: UsageReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Details>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The model families the account offers, from its own list, with what the report says of each.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Typed<crate::model_families::AccountModels>>,
    /// Usage recorded by this Canoa home when the key reports no allowance window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through_canoa: Option<crate::run::spending::ThroughCanoa>,
}

/// What `usage/read` answers.
#[derive(Serialize)]
pub(super) struct UsageAnswer<'a> {
    pub account: &'a UsageRow,
}
