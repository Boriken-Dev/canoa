//! `egress`: one route of the host, handed to a provider that asked its reach for it, and what decides which routes a scope may ask for.
//!
//! The rule is the host's, made where the reach was lent, so a provider cannot name its way to a route it was not given:
//!
//! - `""` is the egress the scope itself uses, and so is the id of the route that scope uses (an account's `route`, else the host's;
//!   the host's own for the host scope). It is always allowed.
//! - Any other id is allowed only when `[network.routes.ID] share_with` names the scope (`host`, `account:NAME`, `session:ID`, or
//!   `account:*`, `session:*`, `*`). There is no default grant, and `system` and `direct` have no table to carry one.
//! - An id the scope may not have, and an id the host has no route for, answer alike: `not_found: no egress ID`.
//!
//! A route that is allowed and does not open is `route: ...` and nothing is sent; no request falls back to a direct one.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the handle is shared between threads"
)]

use std::sync::Arc;

use canoa::egress::{Egress, EgressInfo};
use canoa::environment::files::{self, word};
use canoa::network::Network;
use canoa::reach::{self as kind, HttpReply, HttpRequest, ReachExchange};
use coqui_acp_api::guatiao::library::{Object, ProviderError};

use super::track::Shared;
use super::{Reach, exchange, http, smallest};
use crate::network::routes;

/// The scope as the routes' `share_with` names it: `host`, `account:NAME` or `session:ID`.
pub(super) fn scope_key(scope: &canoa::reach::ReachScope) -> String {
    match &scope.name {
        Some(name) => format!("{}:{name}", scope.kind),
        None => scope.kind.clone(),
    }
}

/// Whether a scope that uses the route `own` (none when it is not known) may ask for `id`; `shared` says whether the person shared the
/// route `id` with the scope, and is asked only for a route that is not the scope's own.
pub(super) fn allowed(own: Option<&str>, id: &str, shared: impl FnOnce() -> bool) -> bool {
    id.is_empty() || own == Some(id) || shared()
}

fn missing(id: &str) -> ProviderError {
    files::failure(word::NOT_FOUND, &format!("no egress {id}"))
}

/// A route a call holds: its network, and what keeps the route open while it does.
struct Handle {
    info: EgressInfo,
    network: Arc<Network>,
    shared: Arc<Shared>,
    max_buffered: u64,
    origins: Option<Arc<http::AccountOrigins>>,
    /// The lease of a route the scope was granted, held for the length of the call.
    _hold: Option<routes::Hold>,
}

impl Egress for Handle {
    fn describe(&self) -> Result<EgressInfo, ProviderError> {
        self.shared.live()?;
        Ok(self.info.clone())
    }

    fn fetch(&self, request: HttpRequest) -> Result<HttpReply, ProviderError> {
        self.shared.live()?;
        let limit = smallest(
            request.max_reply_bytes.unwrap_or(kind::MAX_REPLY_BYTES),
            self.max_buffered,
        );
        http::fetch(&self.network, request, limit, self.origins.as_deref())
    }

    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError> {
        self.shared.live()?;
        let slot = self.shared.acquire()?;
        exchange::begin(
            &self.shared,
            Arc::clone(&self.network),
            request,
            slot,
            self.origins.clone(),
        )
    }
}

impl Reach {
    /// The egress `id` for this call, or `not_found` when the scope may not have it.
    pub(super) fn egress_for(&self, id: &str) -> Result<Object<dyn Egress>, ProviderError> {
        self.shared.live()?;
        let key = scope_key(&self.scope);
        if !allowed(self.route_id.as_deref(), id, || {
            routes::shared_with(id, &key)
        }) {
            return Err(missing(id));
        }
        let own = id.is_empty() || self.route_id.as_deref() == Some(id);
        let (info, network, hold) = if own {
            let info = EgressInfo::new(
                self.route_id.clone().unwrap_or_default(),
                self.scope.route.clone(),
                self.scope.route.clone(),
            );
            (info, self.network()?, None)
        } else {
            let resolved = routes::resolve(Some(id), &key)
                .map_err(|why| kind::failure(kind::word::ROUTE, &why))?;
            let provider = routes::provider_of(id).unwrap_or_default();
            let info = EgressInfo::new(id, id, format!("the route {id}, made by {provider}"));
            (info, resolved.network, resolved.hold)
        };
        Ok(Handle {
            info,
            network,
            shared: Arc::clone(&self.shared),
            max_buffered: self.limits.max_buffered_bytes,
            origins: self.origins.clone(),
            _hold: hold,
        }
        .into_object())
    }
}
