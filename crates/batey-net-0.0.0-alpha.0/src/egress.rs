//! The `egress` kind: one way requests leave this computer, as the host holds it, which a provider asks the host for by id.
//!
//! A route of the host is an egress: a provider that holds one sends requests by that route alone, through its proxy and with its
//! client certificate, and never directly when the route does not open. The host lends it, so the host decides who may have which.
//! An egress ends when the host says so, with the call it was lent for or later.
//!
//! The models are plain data, the same in every language.

use alloc::string::String;

use guatiao::library::{Object, ProviderError};
use guatiao::{FromValue, Schema, ToValue};

use crate::http::{HttpReply, HttpRequest, ReachExchange};

/// The name of the `egress` kind.
pub const KIND: &str = "egress";

/// What an egress is, from [`Egress::describe`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EgressInfo {
    /// The id it is asked for by: the route's name in `[network.routes]` (or `system`, `direct`); empty for the egress of a scope
    /// that uses the host's network as it stands (a session with no route of its own).
    pub id: String,
    /// What a person calls it.
    pub title: String,
    /// Where requests leave by, in a sentence for a log or a page: never an address with a secret.
    pub route: String,
}

impl EgressInfo {
    /// The egress `id`, called `title`, whose requests leave as `route` says.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>, route: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            route: route.into(),
        }
    }
}

/// One route requests leave by.
#[guatiao::kind(object, name = "egress")]
pub trait Egress: Send + Sync {
    /// What this egress is.
    fn describe(&self) -> Result<EgressInfo, ProviderError>;

    /// One request and its whole reply, by this route alone. No retry. A route that does not open is `route: ...` and nothing is sent.
    fn fetch(&self, request: HttpRequest) -> Result<HttpReply, ProviderError>;

    /// One request whose body goes out as it is written and whose reply is read as it comes, by this route alone.
    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError>;
}
