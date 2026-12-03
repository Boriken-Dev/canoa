//! The `egress` kind: one way requests leave this computer, as the host holds it, which a provider asks the host for by id.
//!
//! A route of the host (`[network.routes.ID]`, or the host's own) is an egress: a provider that holds one sends requests by that
//! route alone, through its proxy and with its client certificate, and never directly when the route does not open. The provider
//! does not look an egress up among the loaded providers: it asks the call's [`HostReach`](crate::reach::HostReach) for it
//! ([`HostReach::egress`](crate::reach::HostReach::egress)), so the host decides, for the scope the call is made for, which ones
//! it may have. `""` is the egress the scope itself uses.
//!
//! The requests and replies are the ones [`HostReach::fetch`](crate::reach::HostReach::fetch) and `begin` use, with the same words
//! for a failure ([`crate::reach::word`]). An egress ends with the call that was lent it.
//!
//! The models are plain data, the same in every language.

use alloc::string::String;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};

use crate::reach::{HttpReply, HttpRequest, ReachExchange};

/// The name of the `egress` kind.
pub const KIND: &str = "egress";

/// What an egress is, from [`Egress::describe`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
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

/// One route requests leave by. Handed out by [`HostReach::egress`](crate::reach::HostReach::egress) for the length of one call.
#[coqui_acp_api::guatiao::kind(object, name = "egress", crate = ::coqui_acp_api::guatiao)]
pub trait Egress: Send + Sync {
    /// What this egress is.
    fn describe(&self) -> Result<EgressInfo, ProviderError>;

    /// One request and its whole reply, by this route alone. No retry. A route that does not open is `route: ...` and nothing is sent.
    fn fetch(&self, request: HttpRequest) -> Result<HttpReply, ProviderError>;

    /// One request whose body goes out as it is written and whose reply is read as it comes, by this route alone.
    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError>;
}
