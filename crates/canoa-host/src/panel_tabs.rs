//! The kinds of tab the application's panel can open, as the providers of this host offer them: each is a provider of the `panel_tab`
//! kind, the ones the host carries (a terminal, its own log) registered the way an extension's are, and those the libraries of
//! canoa.cfg's entries and extensions add. Nothing here names a kind: the application opens what a provider says of its tab.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the catalog is the host's"
)]

use canoa::reach::HostReach;
use std::sync::Arc;

use canoa::panel_tab::{
    PanelTab, Place, RenderRequest, Shows, SurfaceAction, TabInfo, TailRequest,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use serde::Serialize;

use crate::config::Config;

#[cfg(test)]
pub(crate) mod standin;

/// The origin of the kinds the host itself carries.
pub(crate) const BUILT_IN: &str = "built-in";

/// A shell on the host.
#[derive(Default, Provider)]
#[provider(PanelTab, id = "terminal_tab", crate = ::coqui_acp_api::guatiao)]
pub struct TerminalTab;

impl PanelTab for TerminalTab {
    fn render(&self, _: RenderRequest, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn act(&self, _: SurfaceAction, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn describe(&self) -> Result<TabInfo, ProviderError> {
        let mut info = TabInfo::new("terminal", "Terminal", Shows::Terminal);
        info.icon = Some("terminal".to_owned());
        info.help = Some("A shell on this host, in the session's folder.".to_owned());
        Ok(info)
    }

    fn tail(&self, _request: TailRequest, _reach: &dyn HostReach) -> Result<String, ProviderError> {
        Ok(String::new())
    }
}

/// The host's own log.
#[derive(Default, Provider)]
#[provider(PanelTab, id = "trace_log_tab", crate = ::coqui_acp_api::guatiao)]
pub struct LogsTab;

impl PanelTab for LogsTab {
    fn render(&self, _: RenderRequest, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn act(&self, _: SurfaceAction, _: &dyn HostReach) -> Result<String, ProviderError> {
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this tab shows no surface",
        ))
    }

    fn describe(&self) -> Result<TabInfo, ProviderError> {
        let mut info = TabInfo::new("logs", "Logs", Shows::Log);
        info.icon = Some("article".to_owned());
        info.help = Some("What this host logged lately.".to_owned());
        Ok(info)
    }

    fn tail(&self, request: TailRequest, _reach: &dyn HostReach) -> Result<String, ProviderError> {
        let lines = request.lines.min(canoa::panel_tab::MAX_TAIL_LINES) as usize;
        Ok(crate::host_log::tail(lines))
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-panel-tabs",
    version = env!("CARGO_PKG_VERSION"),
    providers = [TerminalTab, LogsTab]
);

/// One kind a registry offers.
struct Entry {
    origin: String,
    registry: Arc<Registry>,
    key: String,
    info: TabInfo,
    launchers: Option<std::path::PathBuf>,
}

impl Entry {
    fn with<T>(
        &self,
        body: impl FnOnce(&dyn PanelTab) -> Result<T, ProviderError>,
    ) -> Result<T, String> {
        let offer = self
            .registry
            .offer::<dyn PanelTab>(&self.key)
            .ok_or_else(|| format!("the provider {} is gone", self.key))?
            .map_err(|_| format!("{} is not a panel_tab", self.key))?;
        let instance = offer
            .default_instance()
            .ok_or_else(|| format!("{} needs settings", self.key))?;
        body(instance).map_err(|error| error.to_string())
    }
}

/// The kinds of tab this host offers, from every registry it was given.
pub(crate) struct TabCatalog {
    entries: Vec<Entry>,
}

impl core::fmt::Debug for TabCatalog {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(self.entries.iter().map(|entry| &entry.info.id))
            .finish()
    }
}

fn built_in() -> Result<Registry, String> {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local("canoa-panel-tabs", library)
        .map_err(|error| format!("canoa-panel-tabs: {error}"))?;
    if loading.loaded().is_none() {
        return Err("canoa-panel-tabs was not accepted".to_owned());
    }
    Ok(registry)
}

/// One tab of `panel_tabs/list`.
#[derive(Debug, Serialize)]
pub(crate) struct TabRow {
    id: String,
    title: String,
    help: Option<String>,
    icon: Option<String>,
    shows: &'static str,
    shell: Option<String>,
    url: Option<String>,
    origin: String,
    place: &'static str,
    refresh_seconds: Option<u32>,
}

/// `panel_tabs/list`.
#[derive(Debug, Serialize)]
pub(crate) struct TabsList {
    tabs: Vec<TabRow>,
}

impl TabCatalog {
    /// The built-in kinds, then those `registries` offer, each registry as its origin names it. A kind whose id an earlier one took,
    /// or that cannot be described, is left out and logged.
    #[cfg(test)]
    pub(crate) fn from_registries(registries: Vec<(String, Registry)>) -> Self {
        let wrapped: Vec<(String, Arc<Registry>)> = registries
            .into_iter()
            .map(|(origin, registry)| (origin, Arc::new(registry)))
            .collect();
        Self::from_arcs(&wrapped)
    }

    /// As [`Self::from_registries`], sharing cached `Arc<Registry>` handles.
    pub(crate) fn from_arcs(registries: &[(String, Arc<Registry>)]) -> Self {
        let mut found: Vec<(String, Arc<Registry>)> = Vec::new();
        match built_in() {
            Ok(registry) => found.push((BUILT_IN.to_owned(), Arc::new(registry))),
            Err(why) => tracing::warn!("the built-in panel tabs are not offered: {why}"),
        }
        found.extend(registries.iter().cloned());
        let mut entries: Vec<Entry> = Vec::new();
        for (origin, registry) in found {
            let keys: Vec<String> = registry
                .offers::<dyn PanelTab>()
                .filter(|offer| !crate::disabled::off::<dyn PanelTab>(offer.id()))
                .filter_map(|offer| offer.key().map(str::to_owned))
                .collect();
            for key in keys {
                let Some(Ok(offer)) = registry.offer::<dyn PanelTab>(&key) else {
                    continue;
                };
                let Some(info) = offer.default_instance().and_then(|tab| tab.describe().ok())
                else {
                    tracing::warn!(origin, provider = key, "a panel tab cannot be described");
                    continue;
                };
                if let Some(problem) = info.problem() {
                    tracing::warn!(
                        origin,
                        provider = key,
                        "a panel tab is not offered: {problem}"
                    );
                    continue;
                }
                if entries.iter().any(|each| each.info.id == info.id) {
                    tracing::warn!(
                        origin,
                        provider = key,
                        "the panel tab {} is already offered",
                        info.id
                    );
                    continue;
                }
                entries.push(Entry {
                    origin: origin.clone(),
                    registry: Arc::clone(&registry),
                    key,
                    info,
                    launchers: None,
                });
            }
        }
        Self { entries }
    }

    /// The built-in kinds and those the libraries of `config`'s entries and extensions add.
    pub(crate) fn of(config: &Config) -> Self {
        let mut catalog = Self::from_arcs(&crate::control::providers::loaded(config));
        for entry in &mut catalog.entries {
            entry.launchers = crate::overlay_extensions::launchers(config, &entry.origin);
        }
        catalog
    }

    /// The descriptions as `panel_tabs/list` answers them, with the origin of each.
    pub(crate) fn list(&self) -> TabsList {
        let tabs = self
            .entries
            .iter()
            .map(|entry| {
                let info = &entry.info;
                TabRow {
                    id: info.id.clone(),
                    title: info.title.clone(),
                    help: info.help.clone(),
                    icon: info.icon.clone(),
                    shows: match info.shows {
                        Shows::Terminal => "terminal",
                        Shows::Log => "log",
                        Shows::Page => "page",
                        Shows::Surface => "surface",
                    },
                    shell: info.shell.clone(),
                    url: info.url.clone(),
                    origin: entry.origin.clone(),
                    place: match info.place {
                        Place::Bottom => "bottom",
                        Place::SidePanel => "side_panel",
                    },
                    refresh_seconds: info.refresh_seconds,
                }
            })
            .collect();
        TabsList { tabs }
    }

    pub(crate) fn info(&self, id: &str) -> Option<&TabInfo> {
        self.entries
            .iter()
            .find(|entry| entry.info.id == id)
            .map(|entry| &entry.info)
    }

    pub(crate) fn surface(
        &self,
        id: &str,
        work: impl FnOnce(&dyn PanelTab, &TabInfo, &dyn HostReach) -> Result<String, ProviderError>,
    ) -> Result<String, String> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.info.id == id && entry.info.shows == Shows::Surface)
            .ok_or_else(|| format!("the panel tab {id} shows no surface"))?;
        entry.with(|tab| {
            work(
                tab,
                &entry.info,
                &crate::reach::host().with_launchers(entry.launchers.clone()),
            )
        })
    }

    /// The latest `lines` lines of the log kind `id`; an error in words for a kind that is none, shows no log, or whose provider
    /// refuses.
    pub(crate) fn tail(&self, id: &str, lines: u32) -> Result<String, String> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.info.id == id)
            .ok_or_else(|| format!("this host has no panel tab {id}"))?;
        if entry.info.shows != Shows::Log {
            return Err(format!("the panel tab {id} shows no log"));
        }
        let lines = lines.clamp(1, canoa::panel_tab::MAX_TAIL_LINES);
        entry.with(|tab| {
            tab.tail(
                TailRequest::new(lines),
                &crate::reach::host().with_launchers(entry.launchers.clone()),
            )
        })
    }
}
