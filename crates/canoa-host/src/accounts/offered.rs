//! The account providers a registry offers, of coqui-acp's kind and of Canoa's, as one thing the accounts code calls.
//!
//! A provider of [`CanoaAccountProvider`] (a script library written with the SDK, or any library that wants the host's reach) is
//! used wherever one of [`AccountProvider`] is: [`Offered`] is either, and what it builds is an [`AccountProvider`] whose calls
//! carry the reach of the account they are made for ([`Lent`]). So the listing, the sign-in, the renewal, the watch, the usage and
//! the models of an account call one interface whichever kind made the provider, and `[host.disabled]` names a provider by the kind
//! it registered.

use alloc::sync::Arc;

use canoa::acp::CanoaAccountProvider;
use coqui_acp_api::AccountProvider;
use coqui_acp_api::guatiao::Value;
use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::guatiao::library::kind::{InstantiateError, KindMismatch, Offer};

use super::lent::Lent;

/// One account provider a registry offers.
pub(crate) enum Offered {
    /// A provider of coqui-acp's kind.
    Acp(Offer<dyn AccountProvider>),
    /// A provider of Canoa's kind.
    Canoa(Offer<dyn CanoaAccountProvider>),
}

impl Offered {
    /// The provider's id.
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Acp(offer) => offer.id(),
            Self::Canoa(offer) => offer.id(),
        }
    }

    /// The schema of the settings it is built with, when it takes any.
    // typed-boundary: free-form Guatiao's own schema value of the offer, handed on as Guatiao gives it
    pub(crate) fn config_schema(&self) -> Option<&Value> {
        match self {
            Self::Acp(offer) => offer.config_schema(),
            Self::Canoa(offer) => offer.config_schema(),
        }
    }

    /// Whether it is built from settings, as against being one provider with none.
    pub(crate) fn builds_instances(&self) -> bool {
        match self {
            Self::Acp(offer) => offer.builds_instances(),
            Self::Canoa(offer) => offer.builds_instances(),
        }
    }

    /// The provider with no settings, when it takes none.
    pub(crate) fn shared(self) -> Option<Arc<dyn AccountProvider>> {
        match self {
            Self::Acp(offer) => offer.shared(),
            Self::Canoa(offer) => offer.shared().map(Lent::over),
        }
    }

    // typed-boundary: free-form Guatiao's typed settings value, which the offer checks against its schema
    /// The provider built from `config`.
    ///
    /// # Errors
    ///
    /// Why the settings do not build one.
    pub(crate) fn instantiate(
        &self,
        config: &Value,
    ) -> Result<Arc<dyn AccountProvider>, InstantiateError> {
        match self {
            Self::Acp(offer) => offer
                .instantiate(config)
                .map(|built| Arc::new(built) as Arc<dyn AccountProvider>),
            Self::Canoa(offer) => offer
                .instantiate(config)
                .map(|built| Lent::over(Arc::new(built))),
        }
    }
}

/// Every account provider `registry` offers: the ones of coqui-acp's kind, then the ones of Canoa's no coqui-acp one has the id of.
pub(crate) fn offers(registry: &Registry) -> Vec<Offered> {
    let mut found: Vec<Offered> = registry
        .offers::<dyn AccountProvider>()
        .map(Offered::Acp)
        .collect();
    let taken: Vec<String> = found.iter().map(|each| each.id().to_owned()).collect();
    found.extend(
        registry
            .offers::<dyn CanoaAccountProvider>()
            .filter(|offer| !taken.iter().any(|id| id == offer.id()))
            .map(Offered::Canoa),
    );
    found
}

/// The account provider `id` of `registry`, of whichever kind.
///
/// `None` when nothing answers to the id. An id whose provider has no table of coqui-acp's kind, or one that does not validate, is
/// looked for as Canoa's kind; the answer is the table that validates, and otherwise the old kind's own refusal, so that an absent
/// table and an invalid one stay two answers.
pub(crate) fn offer(registry: &Registry, id: &str) -> Option<Result<Offered, KindMismatch>> {
    let acp = registry
        .offer::<dyn AccountProvider>(id)
        .map(|found| found.map(Offered::Acp));
    pick(acp, || {
        registry
            .offer::<dyn CanoaAccountProvider>(id)
            .map(|found| found.map(Offered::Canoa))
    })
}

/// Chooses between the lookup of coqui-acp's kind and the lookup of Canoa's, which is asked only when the first gave no offer: a
/// table of Canoa's kind that validates is taken whatever the old kind's table was.
fn pick<T>(
    old: Option<Result<T, KindMismatch>>,
    reached: impl FnOnce() -> Option<Result<T, KindMismatch>>,
) -> Option<Result<T, KindMismatch>> {
    if matches!(&old, Some(Ok(_))) {
        return old;
    }
    match reached() {
        Some(Ok(found)) => Some(Ok(found)),
        // Neither validates: the old kind's own refusal stands unless it was only that the table is absent.
        Some(Err(why)) => match old {
            Some(Err(refusal)) if refusal != KindMismatch::NoTable => Some(Err(refusal)),
            _ => Some(Err(why)),
        },
        None => old,
    }
}

/// Whether `[host.disabled]` leaves the account provider `id` off, by either kind's name.
pub(crate) fn off(id: &str) -> bool {
    crate::disabled::off::<dyn AccountProvider>(id)
        || crate::disabled::off::<dyn CanoaAccountProvider>(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Lookup = Option<Result<u8, KindMismatch>>;

    fn invalid() -> KindMismatch {
        KindMismatch::HashMismatch {
            expected: 1,
            found: 2,
        }
    }

    #[test]
    fn an_old_kind_table_that_does_not_validate_leaves_canoas_kind_to_be_tried() {
        let found = pick(Some(Err(invalid())), || Some(Ok(7)));
        assert_eq!(found.and_then(Result::ok), Some(7));
    }

    #[test]
    fn an_absent_id_an_absent_table_and_an_invalid_table_stay_three_answers() {
        let absent: Lookup = pick(None, || None);
        assert!(absent.is_none());
        let no_table: Lookup = pick(Some(Err(KindMismatch::NoTable)), || None);
        assert_eq!(
            no_table.expect("the id is known"),
            Err(KindMismatch::NoTable)
        );
        let broken: Lookup = pick(Some(Err(invalid())), || Some(Err(KindMismatch::NoTable)));
        assert_eq!(broken.expect("the id is known"), Err(invalid()));
    }

    #[test]
    fn a_table_that_validates_is_taken_without_asking_the_other_kind() {
        let found = pick(Some(Ok(1)), || panic!("asked"));
        assert_eq!(found.and_then(Result::ok), Some(1));
        let reached = pick(Some(Err(KindMismatch::NoTable)), || Some(Ok(2)));
        assert_eq!(reached.and_then(Result::ok), Some(2));
    }
}
