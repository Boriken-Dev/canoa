//! The instance controller a portal runs its people's hosts with: the provider `[instances] controller` names, from the providers the
//! portal carries (`system`) and the library `[instances] library` loads, given the settings of `[instances.settings]`.

use alloc::sync::Arc;
use std::path::Path;

use canoa::instance_controller::{
    ControllerInfo, InstanceController, Listed, RemoveStorage, Start, Started, Status, StatusOf,
    Stop,
};
use coqui_acp_api::guatiao::Alloc;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};

use super::access::{check_library, open_library};
use super::instance::SYSTEM;
use super::settings::Settings;

/// A controller, and the registry whose code it runs, which is dropped after it.
struct Loaded {
    controller: Arc<dyn InstanceController>,
    _registry: Registry,
}

impl core::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Loaded").finish_non_exhaustive()
    }
}

impl InstanceController for Loaded {
    fn describe(&self) -> Result<ControllerInfo, ProviderError> {
        self.controller.describe()
    }

    fn start(&self, request: Start) -> Result<Started, ProviderError> {
        self.controller.start(request)
    }

    fn stop(&self, request: Stop) -> Result<(), ProviderError> {
        self.controller.stop(request)
    }

    fn status(&self, request: StatusOf) -> Result<Status, ProviderError> {
        self.controller.status(request)
    }

    fn list(&self) -> Result<Vec<Listed>, ProviderError> {
        self.controller.list()
    }

    fn remove_storage(&self, request: RemoveStorage) -> Result<(), ProviderError> {
        self.controller.remove_storage(request)
    }
}

/// The controller `settings.instances` names, built with its settings and described once, so that a setting it refuses stops the
/// portal before it binds.
///
/// # Errors
///
/// A message naming `[instances]`, for a provider that is not there, a library that does not load or is not the portal's alone to
/// write, settings the provider refuses, or a description it cannot be used by.
pub fn build(settings: &Settings) -> Result<Arc<dyn InstanceController>, String> {
    let instances = &settings.instances;
    let mut registry = Registry::new("canoa-portal", env!("CARGO_PKG_VERSION"));
    super::instance::register(&mut registry).map_err(|error| format!("instances: {error}"))?;
    match &instances.library {
        Some(library) => open(&mut registry, library, settings)?,
        None if instances.controller != SYSTEM => {
            return Err(format!(
                "instances: {} is not built in; name the `library` that provides it",
                instances.controller
            ));
        }
        None => {}
    }
    let offer = registry
        .offer::<dyn InstanceController>(&instances.controller)
        .ok_or_else(|| {
            format!(
                "instances: no provider {} of the instance_controller kind",
                instances.controller
            )
        })?
        .map_err(|_| {
            format!(
                "instances: {} is not an instance controller",
                instances.controller
            )
        })?;
    let controller: Arc<dyn InstanceController> = if offer.builds_instances() {
        let value = guatiao_serde::adapt::to_value_in(
            &serde_json::Value::Object(instances.settings.clone()),
            Alloc::rust(),
        )
        .map_err(|_| "instances.settings: cannot be read".to_owned())?;
        let built = offer
            .instantiate(&value)
            .map_err(|error| format!("instances.settings: {error}"))?;
        Arc::new(built)
    } else if instances.settings.is_empty() {
        offer
            .shared()
            .ok_or_else(|| format!("instances: {} needs settings", instances.controller))?
    } else {
        return Err(format!(
            "instances.settings: {} takes none",
            instances.controller
        ));
    };
    let info = controller
        .describe()
        .map_err(|error| format!("instances: {}: {error}", instances.controller))?;
    if let Some(problem) = info.problem() {
        return Err(format!("instances: {}: {problem}", instances.controller));
    }
    Ok(Arc::new(Loaded {
        controller,
        _registry: registry,
    }))
}

fn open(registry: &mut Registry, library: &Path, settings: &Settings) -> Result<(), String> {
    if !settings.libraries_any_owner {
        check_library(library).map_err(|why| format!("instances: library: {why}"))?;
    }
    open_library(registry, library).map_err(|why| format!("instances: library: {why}"))
}
