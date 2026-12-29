//! What the loaded agents say of their vendors, kept for the host's own decisions (which vendor stamps a session, which variable
//! holds its model, which credential standards are whose): the bundled agents' descriptions, and those of every outside library
//! the host has opened. Nothing here names an agent; each fact is a description's.
//!
//! A description is kept for the life of the process: the strings are leaked once, so a lookup answers `&'static str`. The set is
//! the few agents a host loads, and a description already kept is not kept again.

use alloc::sync::Arc;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use canoa::store::ProgramStore;
use canoa::vendor::{AgentVendor, VendorInfo};
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};

/// One agent's description, kept.
#[derive(Debug, Clone)]
pub(crate) struct Vendor {
    /// The id the agent goes by.
    pub(crate) agent: &'static str,
    /// Its name for people.
    pub(crate) title: &'static str,
    /// The vendor a session on it is stamped with.
    pub(crate) vendor: Option<&'static str>,
    /// Its id in the standard registry of harnesses.
    pub(crate) aos: Option<&'static str>,
    /// The variable its running model is read from.
    pub(crate) model_variable: Option<&'static str>,
    /// Where it puts a tool's own name in a tool call's `_meta`, as a JSON pointer below `_meta`.
    pub(crate) tool_name: Option<&'static str>,
    /// The folder below a project where it reads skills from.
    pub(crate) skills_folder: Option<&'static str>,
    /// The files of a project's context it loads for itself.
    pub(crate) context_files: Vec<&'static str>,
    /// The variable that names the folder it keeps its own files in.
    pub(crate) home_variable: Option<&'static str>,
    /// That folder when the variable is not set, below the person's home.
    pub(crate) home_folder: Option<&'static str>,
    /// The files in that folder it loads as the person's own instructions.
    pub(crate) home_context_files: Vec<&'static str>,
    /// The credential standards that are the vendor's own.
    pub(crate) standards: Vec<&'static str>,
    /// The names it reports in `initialize`.
    pub(crate) names: Vec<&'static str>,
}

fn keep(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

impl Vendor {
    /// The folder the agent keeps its own files in: where its variable names an absolute one, else its folder below `home`.
    pub(crate) fn folder(
        &self,
        home: Option<&Path>,
        env: &dyn Fn(&str) -> Option<OsString>,
    ) -> Option<PathBuf> {
        let named = self
            .home_variable
            .and_then(env)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        named.or_else(|| Some(below(home?, self.home_folder?)))
    }

    fn of(info: &VendorInfo) -> Self {
        Self {
            agent: keep(&info.agent),
            title: keep(&info.title),
            vendor: info.vendor.as_deref().map(keep),
            aos: info.aos.as_deref().map(keep),
            model_variable: info.model_variable.as_deref().map(keep),
            tool_name: info.tool_name.as_deref().map(keep),
            skills_folder: info.skills_folder.as_deref().map(keep),
            context_files: info.context_files.iter().map(|path| keep(path)).collect(),
            home_variable: info.home_variable.as_deref().map(keep),
            home_folder: info.home_folder.as_deref().map(keep),
            home_context_files: info
                .home_context_files
                .iter()
                .map(|path| keep(path))
                .collect(),
            standards: info.standards.iter().map(|each| keep(&each.id)).collect(),
            names: info.names.iter().map(|name| keep(name)).collect(),
        }
    }
}

/// Process-wide interned table of loaded agent vendor descriptions (bundled vendors first, then extensions).
static KEPT: Mutex<Vec<Vendor>> = Mutex::new(Vec::new());
/// The `AgentVendor` provider each interned vendor was built from, by agent id.
static KEPT_PROVIDERS: Mutex<Vec<(&'static str, Arc<dyn AgentVendor>)>> = Mutex::new(Vec::new());
/// Ensures bundled agent vendor descriptions are registered once per process.
static BUNDLED: OnceLock<()> = OnceLock::new();

fn keep_all(registry: &Registry) {
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut providers = KEPT_PROVIDERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    for offer in registry.offers::<dyn AgentVendor>() {
        let Some(vendor) = offer.shared() else {
            continue;
        };
        let Some(info) = vendor
            .describe()
            .ok()
            .filter(|info| info.problem().is_none())
        else {
            continue;
        };
        crate::network::note_endpoints(info.endpoints.iter().cloned());
        if kept.iter().all(|each| each.agent != info.agent) {
            let record = Vendor::of(&info);
            providers.push((record.agent, Arc::clone(&vendor)));
            kept.push(record);
        }
    }
    crate::gateways::note(registry);
    for offer in registry.offers::<dyn ProgramStore>() {
        if let Some(info) = offer
            .default_instance()
            .and_then(|store| store.describe().ok())
        {
            crate::network::note_endpoints(info.endpoints.into_iter().chain(info.services));
        }
    }
}

/// The bundled agents' descriptions are kept first, whatever is noted.
fn bundled() {
    BUNDLED.get_or_init(|| {
        match crate::control::providers::bundled_registry(crate::bundled::ALL) {
            Ok(registry) => keep_all(&registry),
            Err(why) => tracing::warn!("the bundled agents' descriptions are not kept: {why}"),
        }
        match crate::store::registry::built_in() {
            Ok(registry) => keep_all(&registry),
            Err(why) => tracing::warn!("the built-in stores' endpoints are not kept: {why}"),
        }
    });
}

/// Keeps the descriptions `registry` offers that are not kept yet, and the addresses its agents and stores say their programs reach.
pub(crate) fn note(registry: &Registry) {
    bundled();
    keep_all(registry);
}

/// Keeps the bundled agents' and built-in stores' descriptions, which a caller that reads what they reach needs first.
pub(crate) fn load_bundled() {
    bundled();
}

/// Every description kept: the bundled agents', then the others' in the order they were opened.
pub(crate) fn all() -> Vec<Vendor> {
    bundled();
    KEPT.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The agent whose session carries the AOS harness id `aos`.
pub(crate) fn by_aos(aos: &str) -> Option<Vendor> {
    all().into_iter().find(|each| each.aos == Some(aos))
}

/// The agent whose title is `title` (an entry named as the agent is).
pub(crate) fn by_title(title: &str) -> Option<Vendor> {
    all().into_iter().find(|each| each.title == title)
}

/// The agent that goes by `agent`.
pub(crate) fn by_agent(agent: &str) -> Option<Vendor> {
    all().into_iter().find(|each| each.agent == agent)
}

/// `file`, written with `/`, below `dir`.
pub(crate) fn below(dir: &Path, file: &str) -> PathBuf {
    file.split('/')
        .filter(|part| !part.is_empty())
        .fold(dir.to_path_buf(), |path, part| path.join(part))
}

/// The agent that reports itself as `name` in `initialize`.
pub(crate) fn by_name(name: &str) -> Option<Vendor> {
    all().into_iter().find(|each| each.names.contains(&name))
}

/// The agent a name means: its id, its registry id, the vendor's own name, or a standard of the vendor's.
pub(crate) fn resolve(name: &str) -> Option<Vendor> {
    all().into_iter().find(|each| {
        each.agent == name
            || each.aos == Some(name)
            || each.vendor == Some(name)
            || each.standards.contains(&name)
    })
}

/// Runs `f` on the `agent_vendor` provider of the bundled agent whose id in the standard registry of harnesses is `aos`; `None`
/// when no bundled agent has that id.
pub(crate) fn behave_aos<T>(aos: &str, f: impl FnOnce(&dyn AgentVendor) -> T) -> Option<T> {
    let known = by_aos(aos)?;
    behave(known.agent, f)
}

/// How the agent starts without the person's MCP servers. A vendor without this method gives no instructions.
///
/// # Errors
/// The vendor's own, when it has a way and cannot say it now.
pub(crate) fn without_own_mcp(
    agent: &str,
    request: canoa::vendor::OwnMcpRequest,
) -> Result<Option<canoa::vendor::WithoutOwnMcp>, ProviderError> {
    match behave(agent, |vendor| vendor.without_own_mcp(request)) {
        None => Ok(None),
        Some(Err(error)) if error.status == Status::GUATIAO_ERR_UNSUPPORTED => Ok(None),
        Some(answer) => answer,
    }
}

/// How the bundled agent `agent` is given a gateway the host runs for a session, when it can be.
pub(crate) fn gateway_route(agent: &str) -> Option<canoa::vendor::GatewayRoute> {
    behave(agent, |vendor| vendor.gateway_route())?.ok()?
}

/// Whether the vendor of the agent whose registry id is `aos` says it starts none of the MCP servers a session gives it.
pub(crate) fn takes_no_mcp(aos: Option<&str>) -> bool {
    aos.and_then(|aos| behave_aos(aos, |vendor| vendor.mcp_not_taken()))
        .is_some_and(|said| matches!(said, Ok(Some(_))))
}

/// The limit the vendor of the agent whose registry id is `aos` reads in `said`, the whole last message of a turn that ended
/// as a normal one.
pub(crate) fn limit_notice(aos: &str, said: &str) -> Option<coqui_acp_api::LimitHit> {
    behave_aos(aos, |vendor| vendor.limit_notice(said.to_owned()))?.ok()?
}

/// The model and the effort the model id `id` names to the vendor of the agent whose registry id is `aos`, when it says both.
pub(crate) fn model_effort(aos: Option<&str>, id: &str) -> Option<(String, String)> {
    let said = behave_aos(aos?, |vendor| vendor.model_effort(id.to_owned()))?.ok()??;
    Some((said.model, said.effort))
}

/// What a task asking `model` and `effort` of the agent `aos` sets: a model named with its effort is that model and that effort.
///
/// # Errors
///
/// Both named, when the effort in the model's name is not the one asked beside it.
pub(crate) fn asked_model(
    aos: Option<&str>,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<(Option<String>, Option<String>), String> {
    let split = model.and_then(|name| Some((name, model_effort(aos, name)?)));
    let Some((name, (model, said))) = split else {
        return Ok((model.map(str::to_owned), effort.map(str::to_owned)));
    };
    match effort {
        Some(asked) if asked != said => Err(format!(
            "model {name:?} says effort {said:?} and effort {asked:?} was asked: name one of the two"
        )),
        _ => Ok((Some(model), Some(said))),
    }
}

/// Whether a listing of the ids `listed` has the model `wanted`, under either way the agent `aos` names it.
pub(crate) fn lists_model<'a>(
    aos: Option<&str>,
    mut listed: impl Iterator<Item = &'a str>,
    wanted: &str,
) -> bool {
    let bare = |id: &str| model_effort(aos, id).map_or_else(|| id.to_owned(), |(model, _)| model);
    let wanted = bare(wanted);
    listed.any(|id| bare(id) == wanted)
}

/// Runs `f` on the `agent_vendor` provider of the bundled agent that reports itself as `name` in `initialize`.
pub(crate) fn behave_name<T>(name: &str, f: impl FnOnce(&dyn AgentVendor) -> T) -> Option<T> {
    let known = by_name(name)?;
    behave(known.agent, f)
}

/// Process-wide registry holding the bundled agent vendor providers, initialized once.
static BUNDLED_PROVIDERS: OnceLock<Option<Arc<Registry>>> = OnceLock::new();

/// The registry of the bundled agents' providers, made once and kept for the life of the process.
pub(crate) fn bundled_providers() -> Option<&'static Registry> {
    BUNDLED_PROVIDERS
        .get_or_init(|| {
            crate::control::providers::bundled_registry(crate::bundled::ALL)
                .map(Arc::new)
                .map_err(|why| tracing::warn!("the bundled agents' providers are not kept: {why}"))
                .ok()
        })
        .as_deref()
}

/// Shared handle to the bundled agents' registry.
pub(crate) fn bundled_providers_arc() -> Option<Arc<Registry>> {
    let _ = bundled_providers();
    BUNDLED_PROVIDERS
        .get()
        .and_then(|slot| slot.as_ref())
        .map(Arc::clone)
}

/// Whether the harness provider `harness` in `origin` (`None` for the bundled providers) declares a setting called `key`
/// in its settings schema. False when the registry has no such provider; true when the provider publishes
/// no schema, whose keys are not known.
pub(crate) fn declares(
    origin: Option<&crate::generation::Checked>,
    harness: &str,
    key: &str,
) -> Result<bool, crate::provider::ProviderError> {
    Ok(match origin {
        None => bundled_providers()
            .is_some_and(|registry| crate::kind::declares_setting(registry, harness, key)),
        // A library that does not load declares nothing; one that changed since it was installed is refused as that.
        Some(_) => match crate::kind::registry(origin) {
            Ok(registry) => crate::kind::declares_setting(&registry, harness, key),
            Err(changed @ crate::provider::ProviderError::Tampered { .. }) => return Err(changed),
            Err(_) => false,
        },
    })
}

/// Runs `f` on the `agent_vendor` provider of `agent` (bundled or noted from a loaded library or extension), which is what
/// Canoa asks of an agent beyond its description (the variables an account sets, how a shell is chosen, where its sessions are
/// kept); `None` when no loaded agent goes by that id.
pub(crate) fn behave<T>(agent: &str, f: impl FnOnce(&dyn AgentVendor) -> T) -> Option<T> {
    bundled();
    let vendor = {
        let providers = KEPT_PROVIDERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        providers
            .iter()
            .find(|(id, _)| *id == agent)
            .map(|(_, vendor)| Arc::clone(vendor))
    }?;
    Some(f(&*vendor))
}
