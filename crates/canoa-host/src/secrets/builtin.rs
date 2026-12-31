//! The secret provider of the host's own, registered as a provider of the `secret_provider` kind the way an extension's is: the
//! person's form, which holds nothing and is asked in the app. What keeps secrets is Guácara's.
use canoa::reach::HostReach;

use canoa::secret_provider::{
    Held, Keeping, Named, Names, ProviderInfo, SecretProvider, name_problem,
};
use canoa::status::{bad_value, unsupported};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError};

/// The person's form: it holds nothing, so a secret it is to answer is typed in the app, which the host asks itself.
#[derive(Default, Provider)]
#[provider(SecretProvider, id = "form", crate = ::coqui_acp_api::guatiao)]
pub(crate) struct FormProvider;

impl SecretProvider for FormProvider {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        let mut info = ProviderInfo::new("Form");
        info.description = Some(
            "Asks you in the app, and keeps the value as long as you choose: once, for the session, until Canoa closes or for a time."
                .to_owned(),
        );
        info.needs_person = true;
        Ok(info)
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        Err(unsupported("a form holds nothing to list"))
    }

    fn get(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        check(&request.name)?;
        Ok(Held::none())
    }

    fn put(
        &self,
        _: Keeping,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported(
            "a form keeps nothing: the host keeps it for as long as you chose",
        ))
    }

    fn forget(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported("a form keeps nothing"))
    }
}

fn check(name: &str) -> Result<(), ProviderError> {
    name_problem(name).map_or(Ok(()), |why| Err(bad_value(why)))
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-secret-providers",
    version = env!("CARGO_PKG_VERSION"),
    providers = [FormProvider]
);

/// What a person reads in the descriptions of the secret providers the host carries, for the test that holds each has a Spanish
/// word.
#[cfg(test)]
pub(crate) fn shown_texts() -> std::collections::BTreeSet<String> {
    let form = FormProvider.describe().expect("described");
    let mut shown = std::collections::BTreeSet::from([form.title]);
    shown.extend(form.description);
    let vaults = canoa_guacara::built_in().expect("registered");
    for vaults in canoa_guacara::offered(&vaults) {
        // The vault in memory is there only when the adapter's own tests are built along.
        if vaults.id().ends_with("_memory") {
            continue;
        }
        let info = vaults.info();
        let help = info.description.as_deref();
        shown.extend(canoa::texts::of_description(
            &info.title,
            help,
            vaults.schema(),
            None,
        ));
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::spawner::spawner;

    #[test]
    fn the_form_holds_nothing_keeps_nothing_and_needs_a_person() {
        let form = FormProvider;
        let info = form.describe().unwrap();
        assert!(info.needs_person && !info.can_store && !info.can_list);
        assert!(
            form.get(Named::new("x"), spawner(), &crate::reach::host())
                .unwrap()
                .value
                .is_none()
        );
        assert!(
            form.put(Keeping::new("x", "v"), spawner(), &crate::reach::host())
                .is_err()
        );
        assert!(form.names(spawner(), &crate::reach::host()).is_err());
    }
}
