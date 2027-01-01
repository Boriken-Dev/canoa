//! The lifetime of a streaming exchange lent by the host.

use alloc::sync::Arc;

use batey_net::exchange::{self, Exchange, OwnGate};
use batey_net::http::{HttpHead, HttpRequest, ReachExchange};
use batey_net::network::Network;
use coqui_acp_api::guatiao::library::{Object, ProviderError};

use super::check_account_request;
use super::track::{Ends, Shared, Slot};

impl Ends for Exchange {
    fn end(&self) {
        let _ = self.cancel();
    }

    fn over(&self) -> bool {
        self.is_over()
    }
}

struct LentExchange {
    inner: Arc<Exchange>,
    shared: Arc<Shared>,
    _slot: Slot,
}

/// Starts the request and binds its handle to the call that lent it.
pub(super) fn begin(
    shared: &Arc<Shared>,
    network: Arc<Network>,
    request: HttpRequest,
    slot: Slot,
    gate: Option<OwnGate>,
) -> Result<Object<dyn ReachExchange>, ProviderError> {
    check_account_request(&request, gate.is_some())?;
    let inner = Arc::new(exchange::begin(network, request, gate)?);
    shared.keep(Arc::clone(&inner) as Arc<dyn Ends>);
    Ok(LentExchange {
        inner,
        shared: Arc::clone(shared),
        _slot: slot,
    }
    .into_object())
}

impl ReachExchange for LentExchange {
    fn write(&self, data: &[u8]) -> Result<u64, ProviderError> {
        self.shared.live()?;
        self.inner.write(data)
    }

    fn finish(&self) -> Result<HttpHead, ProviderError> {
        self.shared.live()?;
        self.inner.finish()
    }

    fn read(&self, dst: &mut [u8], wait_ms: u64) -> Result<i64, ProviderError> {
        self.shared.live()?;
        self.inner.read(dst, wait_ms)
    }

    fn cancel(&self) -> Result<(), ProviderError> {
        self.shared.live()?;
        self.inner.cancel()
    }
}
