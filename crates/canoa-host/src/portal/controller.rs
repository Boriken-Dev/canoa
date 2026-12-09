//! The instance controller a portal runs its people's hosts with: the provider `[instances] controller` names, from the providers the
//! portal carries (`system`) and the library `[instances] library` loads, given the settings of `[instances.settings]`.

use alloc::sync::Arc;
use canoa::reach::HostReach;
use std::path::Path;

use canoa::instance_controller::{
    ControllerInfo, InstanceController, Listed, RemoveStorage, Start, Started, Status, StatusOf,
    Stop,
};
use coqui_acp_api::guatiao::Alloc;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};

use super::access::{check_library, open_library};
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

    fn start(&self, request: Start, reach: &dyn HostReach) -> Result<Started, ProviderError> {
        self.controller.start(request, reach)
    }

    fn stop(&self, request: Stop, reach: &dyn HostReach) -> Result<(), ProviderError> {
        self.controller.stop(request, reach)
    }

    fn status(&self, request: StatusOf, reach: &dyn HostReach) -> Result<Status, ProviderError> {
        self.controller.status(request, reach)
    }

    fn list(&self, reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError> {
        self.controller.list(reach)
    }

    fn remove_storage(
        &self,
        request: RemoveStorage,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        self.controller.remove_storage(request, reach)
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
    let registry = registry_of(settings)?;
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

/// The providers a portal can name a controller from: its own, the libraries this build carries, and `instances.library`.
fn registry_of(settings: &Settings) -> Result<Registry, String> {
    let mut registry = Registry::new("canoa-portal", env!("CARGO_PKG_VERSION"));
    super::instance::register(&mut registry).map_err(|error| format!("instances: {error}"))?;
    // The libraries this build carries come first, so that a controller of one of them is named by its id alone.
    crate::bundled::register_included(&mut registry)
        .map_err(|error| format!("instances: {error}"))?;
    if let Some(library) = &settings.instances.library {
        open(&mut registry, library, settings)?;
    }
    Ok(registry)
}

/// A provider of the `instance_controller` kind a portal can name, and the form of the settings it takes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kind {
    /// The id `[instances] controller` names it by.
    pub(crate) id: String,
    /// The schema of its `[instances.settings]`, none when it takes none.
    pub(crate) schema: crate::forms::Doc,
}

/// Every controller the portal can name, with the schema of its settings, in id order.
///
/// # Errors
///
/// A message naming `[instances]`, for a library that does not load or is not the portal's alone to write.
pub(crate) fn kinds(settings: &Settings) -> Result<Vec<Kind>, String> {
    let registry = registry_of(settings)?;
    let mut found: Vec<Kind> = registry
        .offers::<dyn InstanceController>()
        .map(|offer| Kind {
            id: offer.id().to_owned(),
            schema: crate::forms::Doc::maybe(offer.config_schema()),
        })
        .collect();
    found.sort_by(|left, right| left.id.cmp(&right.id));
    found.dedup_by(|later, earlier| later.id == earlier.id);
    Ok(found)
}

fn open(registry: &mut Registry, library: &Path, settings: &Settings) -> Result<(), String> {
    if !settings.libraries_any_owner {
        check_library(library).map_err(|why| format!("instances: library: {why}"))?;
    }
    open_library(registry, library).map_err(|why| format!("instances: library: {why}"))
}

#[cfg(test)]
mod tests {
    use canoa::instance_controller::{LinkKind, Storage};
    use canoa_containers::standin::Standin;

    use super::*;

    fn settings(toml: &str) -> Settings {
        Settings::from_toml(toml).expect("settings")
    }

    #[test]
    fn the_system_controller_needs_no_library_and_takes_no_settings_it_does_not_have() {
        let controller = build(&settings("")).expect("the system controller");
        assert_eq!(controller.describe().expect("describe").title, "systemd");
        assert!(
            build(&settings("[instances.settings]\nimage = \"x\""))
                .err()
                .expect("the system controller has no image")
                .contains("instances.settings")
        );
    }

    #[test]
    fn a_container_controller_is_named_by_its_id_alone_and_built_with_its_settings() {
        let engine = Standin::podman();
        let toml = format!(
            "[instances]\ncontroller = \"docker\"\n[instances.settings]\naddress = \"{}\"\nimage = \"registry.example/canoa@sha256:00\"\nengine = \"podman\"\nnetwork = \"canoa\"",
            engine.url()
        );
        let controller = build(&settings(&toml)).expect("the docker controller");
        let info = controller.describe().expect("describe");
        assert_eq!(info.title, "Podman");
        assert_eq!(info.links, [LinkKind::Tcp]);
        assert_eq!(info.storage, [Storage::Persistent, Storage::Instance]);
        assert!(info.maps.per_person && info.maps.root);
        // The engine is not asked to describe it: a controller is built with nothing running.
        assert!(engine.requests().is_empty());
    }

    #[test]
    fn the_kubernetes_controller_is_named_by_its_id_alone_and_a_bad_namespace_stops_the_portal() {
        let cluster = canoa_containers::kube_standin::KubeStandin::new();
        let toml = format!(
            "[instances]
controller = \"kubernetes\"
[instances.settings]
api = \"{}\"
image = \"registry.example/canoa@sha256:00\"
namespace = \"people\"",
            cluster.url()
        );
        let controller = build(&settings(&toml)).expect("the kubernetes controller");
        let info = controller.describe().expect("describe");
        assert_eq!(info.title, "Kubernetes");
        assert_eq!(info.links, [LinkKind::Tcp]);
        assert_eq!(info.storage, [Storage::Persistent, Storage::Instance]);
        assert!(info.maps.root && !info.maps.per_person);
        // The cluster is not asked to describe it: a controller is built with nothing running.
        assert!(cluster.requests().is_empty());
        let why = build(&settings(&toml.replace("people", "Not_A_Namespace")))
            .err()
            .expect("a namespace nobody can have");
        assert!(why.contains("namespace"), "{why}");
    }

    #[test]
    fn a_container_controller_with_settings_it_refuses_stops_the_portal_before_it_binds() {
        let why = build(&settings(
            "[instances]\ncontroller = \"docker\"\n[instances.settings]\nimage = \"registry.example/canoa\"\npull = \"sometimes\"",
        ))
        .err().expect("a pull nobody knows");
        assert!(why.contains("pull"), "{why}");
        let why = build(&settings("[instances]\ncontroller = \"docker\""))
            .err()
            .expect("no image");
        assert!(
            why.contains("image") || why.contains("instances.settings"),
            "{why}"
        );
    }

    #[test]
    fn a_controller_nothing_provides_is_said_so() {
        let why = build(&settings("[instances]\ncontroller = \"nonesuch\""))
            .err()
            .expect("none");
        assert!(why.contains("no provider nonesuch"), "{why}");
    }
}
