//! The rows `providers/list` and `providers/registered` answer, as structs: the app and the command line read the members these
//! name, and a member is never left out of a row (an absent one is `null`) unless its field says so.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// An id and the name a person reads for it: a standard, a mode, an account kind, a sign-in method's kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Titled {
    pub id: String,
    pub title: String,
}

/// One way to sign in to an account provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Login {
    pub id: String,
    pub title: String,
    pub produces: String,
}

/// What an agent's account provider offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Accounts {
    pub provider: String,
    pub title: String,
    pub description: String,
    pub kinds: Vec<Titled>,
    pub logins: Vec<Login>,
    pub usage: Vec<String>,
    pub local: bool,
}

/// How the host starts the program of an agent that reports its quota itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub usage: Option<String>,
}

/// One agent of `providers/list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProviderRow {
    pub id: String,
    pub title: String,
    pub program: String,
    pub vendor: Option<String>,
    pub aos: Option<String>,
    pub model_variable: Option<String>,
    pub standards: Vec<Titled>,
    pub names: Vec<String>,
    pub modes: Vec<Titled>,
    pub mark: Option<String>,
    pub look: Option<String>,
    pub harness: bool,
    pub imports: bool,
    pub markers: Vec<String>,
    pub accounts: Option<Accounts>,
    pub accounts_off: Option<String>,
    pub source: Option<String>,
    pub launch: Option<Launch>,
    pub origin: String,
}

/// A `usage_reader` provider an agent entry's `usage` may name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ReaderRow {
    pub id: String,
    pub origin: String,
}

/// A gateway for the sessions of accounts that run a model on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GatewayRow {
    pub kind: String,
    pub vendor: String,
    pub provider: String,
    pub title: Option<String>,
}

/// The schema and the form of what an entry takes, or `null` when it cannot be described.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Described {
    pub schema: crate::forms::Doc,
    pub form: Value,
}

/// `providers/list`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Listing {
    pub providers: Vec<ProviderRow>,
    pub usage_readers: Vec<ReaderRow>,
    pub gateways: Vec<GatewayRow>,
    pub agent_entry: Option<Described>,
    pub local_agent: Option<Described>,
}

/// One provider of `providers/registered`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RegisteredRow {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub library: String,
    pub origin: String,
    pub off: bool,
    /// The account kinds an account provider makes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
}

/// `providers/registered`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Registered {
    pub providers: Vec<RegisteredRow>,
    pub unknown: Vec<String>,
    pub disabled: std::collections::BTreeMap<String, Vec<String>>,
}
