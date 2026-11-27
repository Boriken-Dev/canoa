//! One model of agentic-host's contracts as the same model of Canoa's, through its guatiao value.
//!
//! The spawner kinds of the two have the same slots and models (their table hashes are equal), so a value written by one reads
//! as the other.

use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Status, ToValue};

/// `model` as a `B`.
pub(crate) fn convert<A: ToValue, B: FromValue>(model: &A) -> Result<B, ProviderError> {
    let value = model.to_value().map_err(|_| {
        ProviderError::new(
            Status::GUATIAO_ERR_INTERNAL,
            "a model could not be written as a value",
        )
    })?;
    B::from_value(&value).map_err(|_| {
        ProviderError::new(
            Status::GUATIAO_ERR_INTERNAL,
            "a model does not read as the other contract's model",
        )
    })
}
