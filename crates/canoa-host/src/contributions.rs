//! What the loaded libraries contribute to the host (`canoa::contribution`): the environment variables every program gets, the
//! settings below and above the person's canoa.cfg, the values extensions share under `[ext.ID]`, and the host services they declare.
//!
//! The host reads every `extension_contribution` provider once its libraries are loaded ([`Collected::collect`]) and keeps the result
//! for the process ([`ensure`] builds it again when the libraries or the person's `[ext.ID]` change). A contribution that fails, names
//! what it may not, or is not the shape of canoa.cfg is dropped with a warning and the files alone are read: a contribution never
//! makes canoa.cfg unreadable.
//!
//! The layers are applied by [`crate::config_store::LayeredStore`], the environment by [`crate::spawn::Command`] and the profile's
//! `extension` layers, and a service is made at the first lookup ([`Collected::service`]) and kept until the process ends.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks and the process environment are std's"
)]

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use canoa::config_store::{LayerRole, json_of, value_of};
use canoa::contribution::{
    Applied, ContributeRequest, DaemonDecl, EnvAction, EnvOp, ExtensionContribution, ServiceDecl,
    Surface, apply_env, enforced_paths, render, secret_ids, strip_protected,
};
use canoa::host_daemon::HostDaemon;
use canoa::reach::ServiceOffer;
use canoa::setup::Need;
use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::guatiao::library::kind::Kind;
use indexmap::IndexMap;
use serde_json::{Map, Value as Json};
use sha2::{Digest as _, Sha256};

use crate::config::{Config, HostEnv};
use crate::profile::{Change, EnvValue, Layer, LayerId, LayerKind, Profile};

/// What one extension contributes, as the host read it.
struct Entry {
    id: String,
    title: String,
    origin: String,
    env: Vec<EnvOp>,
    /// The extension's defaults, with its shared values under `ext.ID`.
    defaults: Json,
    enforced: Json,
    services: Vec<ServiceDecl>,
    daemons: Vec<DaemonDecl>,
    /// What must be in place for the extension as a whole.
    needs: Vec<Need>,
    /// The person's own `[ext.ID]`, which its daemons are planned for.
    settings: Json,
    registry: Arc<Registry>,
}

/// A need an extension states, and the extension that stated it.
#[derive(Debug, Clone)]
pub(crate) struct Declared {
    /// The extension's id.
    pub(crate) extension: String,
    /// What a person calls the extension.
    pub(crate) title: String,
    /// The need, with what it blocks named.
    pub(crate) need: Need,
}

/// What a ready daemon publishes: a layer of defaults and of enforced values and the variables, while it is ready.
#[derive(Debug, Clone)]
pub(crate) struct Published {
    /// The extension that declared the daemon.
    pub(crate) extension: String,
    /// Its title, which the layers' labels name.
    pub(crate) title: String,
    /// The daemon's name.
    pub(crate) daemon: String,
    pub(crate) env: Vec<EnvOp>,
    /// With the daemon's shared values under `ext.ID`.
    pub(crate) defaults: Json,
    pub(crate) enforced: Json,
}

/// A daemon the host runs, as the extension declared it.
pub(crate) struct DaemonSpec {
    pub(crate) extension: String,
    pub(crate) title: String,
    pub(crate) decl: DaemonDecl,
    /// The person's own `[ext.ID]`.
    pub(crate) settings: Json,
    /// The library's registry, whose `host_daemon` provider of `decl.provider` plans it.
    pub(crate) registry: Arc<Registry>,
}

impl DaemonSpec {
    /// `EXTENSION/NAME`: what the daemon is called in logs, states and the layers it publishes.
    pub(crate) fn key(&self) -> String {
        format!("{}/{}", self.extension, self.decl.name)
    }

    /// What changes when the daemon must be started anew: its declaration and the person's settings for it.
    pub(crate) fn fingerprint(&self) -> String {
        format!("{:?}|{}", self.decl, self.settings)
    }
}

/// One layer an extension gives the configuration.
#[derive(Debug, Clone)]
pub(crate) struct ExtLayer {
    /// `ext-defaults:ID` or `ext-enforced:ID`.
    pub(crate) id: String,
    /// What the person is told it is.
    pub(crate) label: String,
    /// The extension's id.
    pub(crate) extension: String,
    pub(crate) role: LayerRole,
    pub(crate) document: Json,
}

impl ExtLayer {
    /// The layer's whole document.
    pub(crate) fn value(&self) -> coqui_acp_api::guatiao::Value {
        value_of(&self.document)
    }

    /// What the document holds at `path`.
    pub(crate) fn value_at(&self, path: &[String]) -> Option<coqui_acp_api::guatiao::Value> {
        path.iter()
            .try_fold(&self.document, |here, key| here.as_object()?.get(key))
            .map(value_of)
    }
}

/// A document the tests of a store give a layer, as the value it holds.
#[cfg(test)]
pub(crate) fn fixture(document: &Json) -> coqui_acp_api::guatiao::Value {
    value_of(document)
}

/// A service name and where it is made.
struct Service {
    offer: ServiceOffer,
    entry: usize,
}

/// Everything the loaded libraries contribute, in the order the libraries were loaded.
pub(crate) struct Collected {
    entries: Vec<Entry>,
    services: Vec<Service>,
    digest: String,
    /// The services made so far, by name: an `Arc<K>` of the kind each was asked for as.
    made: Mutex<BTreeMap<String, Box<dyn Any + Send + Sync>>>,
    /// What the ready daemons publish, by `EXTENSION/NAME`: layers after every extension's own while the daemon is ready.
    dynamic: RwLock<BTreeMap<String, Published>>,
}

impl core::fmt::Debug for Collected {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Collected")
            .field(
                "extensions",
                &self.entries.iter().map(|each| &each.id).collect::<Vec<_>>(),
            )
            .field("services", &self.services.len())
            .finish_non_exhaustive()
    }
}

/// `a` with `b` merged in: tables merge key by key, anything else is replaced.
fn deep_merge(a: &mut Json, b: &Json) {
    match (a, b) {
        (Json::Object(a), Json::Object(b)) => {
            for (key, value) in b {
                match a.get_mut(key) {
                    Some(held) => deep_merge(held, value),
                    None => {
                        a.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (a, b) => *a = b.clone(),
    }
}

fn empty(document: &Json) -> bool {
    document.as_object().is_none_or(Map::is_empty)
}

impl Collected {
    /// Nothing contributed.
    pub(crate) fn none() -> Self {
        Self {
            entries: Vec::new(),
            services: Vec::new(),
            digest: String::new(),
            made: Mutex::new(BTreeMap::new()),
            dynamic: RwLock::new(BTreeMap::new()),
        }
    }

    /// Reads every `extension_contribution` provider of `registries` (each with the name of the origin that loaded it) that
    /// `disabled` leaves on, in the order given. `settings` is the person's `[ext.ID]` from the files alone, and `choice` is
    /// `[host.service_providers]`.
    pub(crate) fn collect(
        registries: &[(String, Arc<Registry>)],
        disabled: &crate::disabled::Disabled,
        settings: &IndexMap<String, Json>,
        choice: &IndexMap<String, String>,
    ) -> Self {
        let mut entries: Vec<Entry> = Vec::new();
        for (origin, registry) in registries {
            for offer in registry.offers::<dyn ExtensionContribution>() {
                if disabled.is_off(<dyn ExtensionContribution as Kind>::NAME, offer.id()) {
                    continue;
                }
                let Some(provider) = offer.default_instance() else {
                    continue;
                };
                let Some(entry) = read_one(origin, registry, offer.id(), provider, settings) else {
                    continue;
                };
                if let Some(first) = entries.iter().find(|each| each.id == entry.id) {
                    tracing::warn!(
                        extension = entry.id,
                        "its contribution is left out: {} already contributes as {}",
                        first.origin,
                        first.id
                    );
                    continue;
                }
                entries.push(entry);
            }
        }
        warn_enforced_overlaps(&entries);
        let services = choose_services(&entries, choice);
        let digest = digest_of(&entries, &services);
        Self {
            entries,
            services,
            digest,
            made: Mutex::new(BTreeMap::new()),
            dynamic: RwLock::new(BTreeMap::new()),
        }
    }

    /// A token that moves when what is contributed does, what a ready daemon publishes included.
    pub(crate) fn digest(&self) -> String {
        let dynamic = self.dynamic.read().unwrap_or_else(PoisonError::into_inner);
        if dynamic.is_empty() {
            return self.digest.clone();
        }
        let mut hash = Sha256::new();
        hash.update(self.digest.as_bytes());
        for (key, each) in dynamic.iter() {
            hash.update(key.as_bytes());
            hash.update(each.defaults.to_string().as_bytes());
            hash.update(each.enforced.to_string().as_bytes());
            hash.update(env_text(&each.env).as_bytes());
        }
        data_encoding::HEXLOWER.encode(&hash.finalize())
    }

    /// Puts what the daemon `key` publishes in force, or takes it out for `None`: the layers are read again where the
    /// [`Collected::digest`] is.
    pub(crate) fn publish(&self, key: &str, published: Option<Published>) {
        let mut dynamic = self.dynamic.write().unwrap_or_else(PoisonError::into_inner);
        match published {
            Some(published) => {
                dynamic.insert(key.to_owned(), published);
            }
            None => {
                dynamic.remove(key);
            }
        }
    }

    /// The daemons the extensions declare, in the order the extensions were loaded.
    pub(crate) fn daemons(&self) -> Vec<DaemonSpec> {
        self.entries
            .iter()
            .flat_map(|entry| {
                entry.daemons.iter().map(|decl| DaemonSpec {
                    extension: entry.id.clone(),
                    title: entry.title.clone(),
                    decl: decl.clone(),
                    settings: entry.settings.clone(),
                    registry: Arc::clone(&entry.registry),
                })
            })
            .collect()
    }

    /// What the extensions need before they run, in the order the extensions were loaded: each extension's own, then each daemon's
    /// (which names the daemon as what it blocks).
    pub(crate) fn needs(&self) -> Vec<Declared> {
        let mut found = Vec::new();
        for entry in &self.entries {
            let mut add = |need: &Need, blocks: Option<String>| {
                let mut need = need.clone();
                if let Some(blocks) = blocks
                    && !need.blocks.contains(&blocks)
                {
                    need.blocks.push(blocks);
                }
                found.push(Declared {
                    extension: entry.id.clone(),
                    title: entry.title.clone(),
                    need,
                });
            };
            for need in &entry.needs {
                add(need, None);
            }
            for decl in &entry.daemons {
                for need in &decl.needs {
                    add(need, Some(format!("daemon:{}/{}", entry.id, decl.name)));
                }
            }
        }
        found
    }

    /// The layers of `role`, lowest first, in the order the extensions were loaded.
    pub(crate) fn layers(&self, role: LayerRole) -> Vec<ExtLayer> {
        let (prefix, label) = match role {
            LayerRole::Defaults => ("ext-defaults", "defaults of"),
            LayerRole::Enforced => ("ext-enforced", "set by"),
            _ => return Vec::new(),
        };
        let own = self.entries.iter().filter_map(|entry| {
            let document = match role {
                LayerRole::Defaults => &entry.defaults,
                _ => &entry.enforced,
            };
            (!empty(document)).then(|| ExtLayer {
                id: format!("{prefix}:{}", entry.id),
                label: format!("{label} {}", entry.title),
                extension: entry.id.clone(),
                role,
                document: document.clone(),
            })
        });
        let dynamic = self.dynamic.read().unwrap_or_else(PoisonError::into_inner);
        let published: Vec<ExtLayer> = dynamic
            .values()
            .filter_map(|each| {
                let document = match role {
                    LayerRole::Defaults => &each.defaults,
                    _ => &each.enforced,
                };
                (!empty(document)).then(|| ExtLayer {
                    id: format!("{prefix}:{}.{}", each.extension, each.daemon),
                    label: format!("{label} {} ({})", each.title, each.daemon),
                    extension: each.extension.clone(),
                    role,
                    document: document.clone(),
                })
            })
            .collect();
        own.chain(published).collect()
    }

    /// The environment operations of each extension, in load order, with the extension's id, and after them each ready daemon's.
    /// A secret or a template stands in its operation's value as the text it is (`{secret:ID}` for a secret): what makes it a value
    /// is [`start_value`], when a process starts, so nothing here reads the store or holds a secret.
    pub(crate) fn env_groups(&self) -> Vec<(String, Vec<EnvOp>)> {
        let own = self
            .entries
            .iter()
            .filter(|entry| !entry.env.is_empty())
            .map(|entry| (entry.id.clone(), entry.env.clone()));
        let dynamic = self.dynamic.read().unwrap_or_else(PoisonError::into_inner);
        let published = dynamic
            .values()
            .filter(|each| !each.env.is_empty())
            .map(|each| (each.extension.clone(), each.env.clone()));
        own.chain(published)
            .map(|(extension, ops)| {
                let ops = ops.into_iter().map(marked).collect();
                (extension, ops)
            })
            .filter(|(_, ops): &(String, Vec<EnvOp>)| !ops.is_empty())
            .collect()
    }

    /// The host services, as the host uses them: each name once.
    pub(crate) fn services(&self) -> Vec<ServiceOffer> {
        self.services
            .iter()
            .map(|each| each.offer.clone())
            .collect()
    }

    /// The host service `name`.
    pub(crate) fn service_offer(&self, name: &str) -> Option<ServiceOffer> {
        self.services
            .iter()
            .find(|each| each.offer.name == name)
            .map(|each| each.offer.clone())
    }

    /// The service `name` as a provider of `K`, made at the first lookup from the provider's default instance and kept.
    ///
    /// # Errors
    ///
    /// Why there is no such service, it is not a `K`, or it could not be made.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the lookup a Rust provider of the host makes once an extension declares a service it uses"
        )
    )]
    pub(crate) fn service<K: ?Sized + Kind + Send + Sync + 'static>(
        &self,
        name: &str,
    ) -> Result<Arc<K>, String> {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(held) = made.get(name) {
            return held
                .downcast_ref::<Arc<K>>()
                .cloned()
                .ok_or_else(|| format!("the service {name} is not a {}", K::NAME));
        }
        let found = self
            .services
            .iter()
            .find(|each| each.offer.name == name)
            .ok_or_else(|| format!("no service {name}"))?;
        let entry = &self.entries[found.entry];
        let offer = entry
            .registry
            .offers::<K>()
            .find(|each| each.id() == found.offer.provider)
            .ok_or_else(|| {
                format!(
                    "the service {name}'s provider {} is not a {}",
                    found.offer.provider,
                    K::NAME
                )
            })?;
        // A provider that only builds instances from a configuration has no default instance to share: the kind's own code makes
        // one from `[ext.ID.services.NAME]` (`Offer::instantiate`), which a caller that names the kind does.
        let made_one: Arc<K> = offer.shared().ok_or_else(|| {
            format!(
                "the service {name} is built from [ext.{}.services.{name}] and has no instance to share",
                entry.id
            )
        })?;
        made.insert(name.to_owned(), Box::new(Arc::clone(&made_one)));
        Ok(made_one)
    }

    /// The layers a profile of an agent session starts from, below the built-in one: for each extension with variables for this
    /// session, one `extension` layer holding them as that extension and the ones before it leave them. `harness` is the AOS
    /// harness id of the agent, when known.
    pub(crate) fn profile_layers(&self, harness: Option<&str>) -> Vec<Layer> {
        let groups = self.env_groups();
        if groups.is_empty() {
            return Vec::new();
        }
        let applied = apply_env(
            &groups,
            Surface::Agent { harness },
            cfg!(windows),
            &|name| std::env::var(name).ok(),
        );
        let mut layers: Vec<Layer> = Vec::new();
        for Applied {
            extension,
            name,
            value,
        } in applied
        {
            let at = match layers.iter().position(|layer| layer.id.name == extension) {
                Some(at) => at,
                None => {
                    layers.push(Layer::new(
                        LayerId::new(LayerKind::Extension, extension.clone()),
                        None,
                        Profile::default(),
                    ));
                    layers.len() - 1
                }
            };
            let change = match value {
                Some(value) if names_a_secret(&value) => {
                    // A credential is read when the session starts, and the report shows the text with its secrets' ids.
                    if let Some(id) = secret_ids(&value)
                        .into_iter()
                        .find(|id| crate::stored_secrets::get(id).is_none())
                    {
                        tracing::warn!(
                            extension = extension.as_str(),
                            variable = name.as_str(),
                            "a variable is left out: the secret {id} it needs is not in the store"
                        );
                        continue;
                    }
                    Change::Set(EnvValue::Template(value))
                }
                Some(value) => Change::Set(EnvValue::Value(value)),
                None => Change::Remove,
            };
            layers[at].profile.env.insert(name, change);
        }
        layers
    }
}

/// `op` with a secret or a template as its value's text, `{secret:ID}` for a secret.
fn marked(mut op: EnvOp) -> EnvOp {
    if let Some(id) = op.secret.take() {
        op.value = Some(format!("{{secret:{id}}}"));
    } else if let Some(template) = op.template.take() {
        op.value = Some(template);
    }
    op
}

/// Whether `value` names a secret of the host's store, which is read when a process starts.
pub(crate) fn names_a_secret(value: &str) -> bool {
    !secret_ids(value).is_empty()
}

/// The text a variable has when a process starts: `value` with each `{secret:ID}` made what the host's store holds. `None` when a
/// secret it names is not there, with the log naming the variable and the secret's id, never a value.
pub(crate) fn start_value(extension: &str, name: &str, value: &str) -> Option<String> {
    if !names_a_secret(value) {
        return Some(value.to_owned());
    }
    let mut lacking = String::new();
    let text = render(value, None, &mut |id| {
        let found = crate::stored_secrets::get(id);
        if found.is_none() {
            lacking = id.to_owned();
        }
        found.map(|held| held.to_string())
    });
    match text {
        Ok(text) => Some(text),
        Err(_) => {
            tracing::warn!(
                extension,
                variable = name,
                "a variable is left out: the secret {lacking} it needs is not in the store"
            );
            None
        }
    }
}

/// What an operation says, as text a digest is made from: a secret by its id.
fn env_text(ops: &[EnvOp]) -> String {
    use core::fmt::Write as _;
    let mut text = String::new();
    for op in ops {
        let _ = writeln!(
            text,
            "{}\u{0}{:?}\u{0}{:?}\u{0}{:?}\u{0}{:?}\u{0}{:?}\u{0}{:?}",
            op.name, op.action, op.value, op.secret, op.template, op.scope, op.places
        );
    }
    text
}

/// The defaults and the enforced layer a contribution gives: the person's `[ext.ID]` holds `shared` in the defaults, and
/// what the host may not take from a contribution, or cannot read as canoa.cfg, is left out with the log's word for it.
pub(crate) fn documents_of(
    extension: &str,
    defaults: &coqui_acp_api::guatiao::Value,
    shared: &coqui_acp_api::guatiao::Value,
    enforced: &coqui_acp_api::guatiao::Value,
) -> (Json, Json) {
    let mut defaults = layer_of(extension, "defaults", defaults);
    let shared = json_of(shared).unwrap_or(Json::Null);
    if !empty(&shared) {
        let mut under = Map::new();
        under.insert(
            "ext".to_owned(),
            Json::Object(Map::from_iter([(extension.to_owned(), shared)])),
        );
        deep_merge(&mut defaults, &Json::Object(under));
    }
    let enforced = layer_of(extension, "enforced", enforced);
    (
        checked(extension, "defaults", defaults),
        checked(extension, "enforced", enforced),
    )
}

fn read_one(
    origin: &str,
    registry: &Arc<Registry>,
    provider_id: &str,
    provider: &dyn ExtensionContribution,
    settings: &IndexMap<String, Json>,
) -> Option<Entry> {
    let info = match provider.describe() {
        Ok(info) => info,
        Err(why) => {
            tracing::warn!(provider = provider_id, "its description is not used: {why}");
            return None;
        }
    };
    if let Some(problem) = info.problem() {
        tracing::warn!(
            provider = provider_id,
            "its description is not used: {problem}"
        );
        return None;
    }
    let own = settings
        .get(&info.id)
        .cloned()
        .unwrap_or_else(|| Json::Object(Map::new()));
    let request =
        ContributeRequest::new(std::env::consts::OS, std::env::consts::ARCH, value_of(&own));
    let contributed = match provider.contribute(request, &crate::reach::host()) {
        Ok(contributed) => contributed,
        Err(why) => {
            tracing::warn!(extension = info.id, "its contribution is left out: {why}");
            return None;
        }
    };
    let env: Vec<EnvOp> = contributed
        .env
        .into_iter()
        .filter(|op| match op.problem() {
            Some(problem) => {
                tracing::warn!(extension = info.id, "a variable is left out: {problem}");
                false
            }
            None => true,
        })
        .collect();
    let services: Vec<ServiceDecl> = contributed
        .services
        .into_iter()
        .filter(|decl| declared_ok(&info.id, decl, registry))
        .collect();
    let (defaults, enforced) = documents_of(
        &info.id,
        &contributed.defaults,
        &contributed.shared,
        &contributed.enforced,
    );
    let mut daemons: Vec<DaemonDecl> = Vec::new();
    for decl in contributed.daemons {
        if daemon_ok(&info.id, &decl, registry, &daemons) {
            daemons.push(decl);
        }
    }
    let mut needs: Vec<Need> = Vec::new();
    for need in contributed.needs {
        if let Some(problem) = need.problem() {
            tracing::warn!(extension = info.id, "a need is left out: {problem}");
        } else if needs.iter().any(|each| each.id == need.id) {
            tracing::warn!(
                extension = info.id,
                "the need {} is stated twice: the first stays",
                need.id
            );
        } else {
            needs.push(need);
        }
    }
    Some(Entry {
        id: info.id,
        title: info.title,
        origin: origin.to_owned(),
        env,
        defaults,
        enforced,
        services,
        daemons,
        needs,
        settings: own,
        registry: Arc::clone(registry),
    })
}

/// `document` when canoa.cfg's reader accepts it as a layer, else nothing, with the reader's words in the log.
fn checked(extension: &str, what: &str, document: Json) -> Json {
    match crate::config::check_layer_document(&value_of(&document)) {
        Ok(()) => document,
        Err(why) => {
            tracing::warn!(extension, "its {what} are left out: {why}");
            Json::Object(Map::new())
        }
    }
}

/// The document of one layer an extension gave, without what it may not say.
fn layer_of(extension: &str, what: &str, value: &coqui_acp_api::guatiao::Value) -> Json {
    let mut document = json_of(value).unwrap_or(Json::Null);
    if !document.is_object() {
        if !document.is_null() {
            tracing::warn!(extension, "its {what} are not a table and are left out");
        }
        return Json::Object(Map::new());
    }
    for path in strip_protected(&mut document) {
        tracing::warn!(
            extension,
            "{path} is left out of its {what}: it decides which libraries load"
        );
    }
    document
}

/// Whether the service `decl` can be used: a name that is a word, and a provider of this extension's library that serves the kind.
fn declared_ok(extension: &str, decl: &ServiceDecl, registry: &Registry) -> bool {
    if let Some(problem) = decl.problem() {
        tracing::warn!(extension, "a service is left out: {problem}");
        return false;
    }
    let serves = registry
        .providers_of(&decl.provider)
        .any(|provider| provider.supports(&decl.kind));
    if !serves {
        tracing::warn!(
            extension,
            "the service {} is left out: no provider {} serves {}",
            decl.name,
            decl.provider,
            decl.kind
        );
    }
    serves
}

/// Whether the daemon `decl` can be used: a name no other daemon of the extension has, and a provider of this extension's library
/// that serves `host_daemon`.
pub(crate) fn daemon_ok(
    extension: &str,
    decl: &DaemonDecl,
    registry: &Registry,
    held: &[DaemonDecl],
) -> bool {
    if let Some(problem) = decl.problem() {
        tracing::warn!(extension, "a daemon is left out: {problem}");
        return false;
    }
    if held.iter().any(|each| each.name == decl.name) {
        tracing::warn!(
            extension,
            "the daemon {} is declared twice: the first stays",
            decl.name
        );
        return false;
    }
    let serves = registry
        .offers::<dyn HostDaemon>()
        .any(|offer| offer.id() == decl.provider);
    if !serves {
        tracing::warn!(
            extension,
            "the daemon {} is left out: no provider {} serves host_daemon",
            decl.name,
            decl.provider
        );
    }
    serves
}

fn warn_enforced_overlaps(entries: &[Entry]) {
    for (at, later) in entries.iter().enumerate() {
        let fixed = enforced_paths(&later.enforced);
        for earlier in &entries[..at] {
            for path in enforced_paths(&earlier.enforced) {
                if canoa::contribution::conflicts(&path, &fixed).is_some() {
                    tracing::warn!(
                        "{} is set by {} and by {}: the later one wins",
                        path.join("."),
                        earlier.id,
                        later.id
                    );
                }
            }
        }
    }
}

/// One service per name: the first declared, unless `[host.service_providers]` names another's provider. A name two extensions
/// declare is warned about, naming both.
fn choose_services(entries: &[Entry], choice: &IndexMap<String, String>) -> Vec<Service> {
    let mut chosen: Vec<Service> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        for decl in &entry.services {
            let mut offer = ServiceOffer::new(&decl.name, &decl.kind, &decl.provider, &entry.id);
            offer.title.clone_from(&decl.title);
            match chosen.iter().position(|each| each.offer.name == decl.name) {
                None => chosen.push(Service { offer, entry: at }),
                Some(held) => {
                    let wanted = choice.get(&decl.name);
                    let takes = wanted == Some(&decl.provider)
                        && wanted != Some(&chosen[held].offer.provider);
                    tracing::warn!(
                        service = decl.name,
                        "declared by {} and by {}: {} is used",
                        chosen[held].offer.extension,
                        entry.id,
                        if takes {
                            &entry.id
                        } else {
                            &chosen[held].offer.extension
                        }
                    );
                    if takes {
                        chosen[held] = Service { offer, entry: at };
                    }
                }
            }
        }
    }
    for (name, provider) in choice {
        if !chosen.iter().any(|each| &each.offer.name == name) {
            tracing::warn!("[host.service_providers] names {name}, which no extension declares");
        } else if !chosen
            .iter()
            .any(|each| &each.offer.name == name && &each.offer.provider == provider)
        {
            tracing::warn!(
                "[host.service_providers] {name} names {provider}, which does not declare it"
            );
        }
    }
    chosen
}

fn digest_of(entries: &[Entry], services: &[Service]) -> String {
    let mut hash = Sha256::new();
    for entry in entries {
        hash.update(entry.id.as_bytes());
        hash.update(entry.defaults.to_string().as_bytes());
        hash.update(entry.enforced.to_string().as_bytes());
        hash.update(env_text(&entry.env).as_bytes());
        hash.update(format!("{:?}", entry.daemons).as_bytes());
        hash.update(format!("{:?}", entry.needs).as_bytes());
        hash.update(entry.settings.to_string().as_bytes());
    }
    for service in services {
        hash.update(format!("{:?}", service.offer).as_bytes());
    }
    data_encoding::HEXLOWER.encode(&hash.finalize())
}

/// What the host holds for this process: the contributions read, and `[host.env]`.
struct State {
    key: String,
    collected: Arc<Collected>,
    host_env: Arc<IndexMap<String, HostEnv>>,
}

/// What this process last read of the loaded libraries' contributions, and of `[host.env]`: one for the process, since a program is
/// started from any thread.
static CURRENT: RwLock<Option<State>> = RwLock::new(None);

#[cfg(test)]
std::thread_local! {
    /// What a test names for its own thread, which `current` answers before the process's.
    static NAMED: core::cell::RefCell<Option<Arc<Collected>>> = const { core::cell::RefCell::new(None) };
}

/// Makes `collected` what the calling thread's test is contributed, until the guard drops.
#[cfg(test)]
pub(crate) fn naming(collected: Arc<Collected>) -> NamedGuard {
    NAMED.with(|named| *named.borrow_mut() = Some(collected));
    NamedGuard
}

#[cfg(test)]
pub(crate) struct NamedGuard;

#[cfg(test)]
impl Drop for NamedGuard {
    fn drop(&mut self) {
        NAMED.with(|named| *named.borrow_mut() = None);
    }
}

/// What the loaded libraries contribute now; nothing before [`ensure`] has read them.
pub(crate) fn current() -> Arc<Collected> {
    #[cfg(test)]
    if let Some(named) = NAMED.with(|named| named.borrow().clone()) {
        return named;
    }
    CURRENT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or_else(
            || Arc::new(Collected::none()),
            |state| Arc::clone(&state.collected),
        )
}

/// `[host.env]` of the configuration this process last read.
pub(crate) fn host_env() -> Arc<IndexMap<String, HostEnv>> {
    CURRENT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or_else(
            || Arc::new(IndexMap::new()),
            |state| Arc::clone(&state.host_env),
        )
}

/// What names the libraries and the person's settings a contribution is read from: when it changes, the contributions are read
/// again.
fn key_of(config: &Config) -> String {
    let mut hash = Sha256::new();
    hash.update(format!("{:?}", config.entries).as_bytes());
    hash.update(format!("{:?}", config.extensions).as_bytes());
    hash.update(format!("{:?}", config.allow_extensions).as_bytes());
    hash.update(format!("{:?}", config.overlay_python).as_bytes());
    hash.update(format!("{:?}", config.notifications).as_bytes());
    hash.update(format!("{:?}", config.history).as_bytes());
    hash.update(format!("{:?}", config.disabled).as_bytes());
    hash.update(format!("{:?}", config.ext).as_bytes());
    hash.update(format!("{:?}", config.service_providers).as_bytes());
    hash.update(format!("{:?}", config.env).as_bytes());
    data_encoding::HEXLOWER.encode(&hash.finalize())
}

/// What `config`'s libraries contribute, read when it differs from what was read last (the libraries or the person's `[ext.ID]`
/// changed) and kept for the process. `config` is the person's files alone.
pub(crate) fn ensure(config: &Config) -> Arc<Collected> {
    let key = key_of(config);
    if let Some(state) = CURRENT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .filter(|state| state.key == key)
    {
        return Arc::clone(&state.collected);
    }
    let registries = crate::control::providers::loaded(config);
    let collected = Arc::new(Collected::collect(
        &registries,
        &config.disabled,
        &config.ext,
        &config.service_providers,
    ));
    *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = Some(State {
        key,
        collected: Arc::clone(&collected),
        host_env: Arc::new(config.env.clone()),
    });
    // What the extensions need follows what they contribute.
    crate::setup::changed();
    collected
}

/// The files this process last read canoa.cfg from, which a provider's `config` read goes through.
static LAYERS: RwLock<Option<crate::config::Layers>> = RwLock::new(None);

/// Remembers `layers` as canoa.cfg's files.
pub(crate) fn note_layers(layers: &crate::config::Layers) {
    let mut held = LAYERS.write().unwrap_or_else(PoisonError::into_inner);
    if held.as_ref() != Some(layers) {
        *held = Some(layers.clone());
    }
}

fn noted_layers() -> Option<crate::config::Layers> {
    // A test that names its own contributions reads no file another test left noted.
    #[cfg(test)]
    if NAMED.with(|named| named.borrow().is_some()) {
        return None;
    }
    LAYERS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// What the host's configuration holds at `path` (keys joined with `.`): the highest of the extensions' enforced layers, the files
/// and the extensions' defaults, with the layer it comes from.
pub(crate) fn config_at(path: &str) -> Result<canoa::reach::ConfigHeld, String> {
    use canoa::config_store::{ConfigStore as _, Key};
    let keys: Vec<String> = path.split('.').map(str::to_owned).collect();
    if let Some(problem) = canoa::config_store::path_problem(&keys) {
        return Err(problem);
    }
    let reach = crate::reach::host();
    let layers = noted_layers();
    let held = match &layers {
        Some(layers) => crate::config_store::LayeredStore::of(layers).get(Key::new(keys), &reach),
        None => {
            crate::config_store::LayeredStore::without_files(current()).get(Key::new(keys), &reach)
        }
    }
    .map_err(|error| error.to_string())?;
    Ok(canoa::reach::ConfigHeld::new(
        held.value
            .as_ref()
            .and_then(json_of)
            .map(|value| value.to_string()),
        held.layer,
    ))
}

/// The operations `[host.env]` stands for, as the group of the person's own: a value, a variable of the host's, the contents of a
/// file, a removal, or paths put first or last. What cannot be read leaves its variable alone, with a warning.
pub(crate) fn host_env_ops(table: &IndexMap<String, HostEnv>) -> Vec<EnvOp> {
    let mut ops = Vec::new();
    for (name, each) in table {
        let set = |value: String| EnvOp::new(name.as_str(), EnvAction::Set, Some(value));
        if let Some(value) = &each.value {
            ops.push(set(value.clone()));
        } else if let Some(from) = &each.from_env {
            match std::env::var(from) {
                Ok(value) => ops.push(set(value)),
                Err(_) => {
                    tracing::warn!("[host.env.{name}] {from} is not set: {name} is left alone")
                }
            }
        } else if let Some(file) = &each.from_file {
            match std::fs::read_to_string(file) {
                Ok(text) => ops.push(set(text
                    .strip_suffix('\n')
                    .map(|rest| rest.strip_suffix('\r').unwrap_or(rest))
                    .unwrap_or(&text)
                    .to_owned())),
                Err(error) => {
                    tracing::warn!(
                        "[host.env.{name}] {file} cannot be read ({error}): {name} is left alone"
                    );
                }
            }
        } else if each.remove {
            ops.push(EnvOp::new(name.as_str(), EnvAction::Remove, None));
        }
        if let Some(paths) = &each.prepend {
            ops.push(EnvOp::new(
                name.as_str(),
                EnvAction::Prepend,
                Some(paths.clone()),
            ));
        }
        if let Some(paths) = &each.append {
            ops.push(EnvOp::new(
                name.as_str(),
                EnvAction::Append,
                Some(paths.clone()),
            ));
        }
    }
    ops
}

#[cfg(test)]
pub(crate) mod tests;
