//! Route adapters and shared request helpers dispatched by [`super::dispatch::ROUTES`].
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and JSON are std's"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use guatiao::{FromValue, ToValue};
use serde::Deserialize;
use serde_json::Value;

use crate::worktree::Worktrees;

use super::overlays::rows::{
    ApplyParams, CatalogReadParams, CatalogRemoveParams, CheckParams, FetchParams, InstalledParams,
    NameParams, SaveParams, SkillNameParams, SkillSourceParams, TokenParams, UpdatesParams,
};
use super::params::{read, reply};
use super::typed_wire::Typed;

use super::{
    BAD_PARAMS, Caller, Control, DENIED, Grant, NOT_FOUND, REFUSED, allow, assist_voice, bad,
    choices, discover, error_line, file_viewers, files, hosting, kb_offers, looks, notify,
    panel_tabs, profile_items, providers, registry, settings_sections, speech_offers, usage_read,
};

/// `[notifications]`, read for where each notifier's code comes from.
#[derive(Default, Deserialize)]
#[serde(default)]
struct NotifierOrigins {
    notifiers: BTreeMap<String, crate::speech_scripts::WrittenOrigin>,
}

impl Control {
    pub(super) fn r_ledger_list(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.list(caller, params)
    }

    pub(super) fn r_running_sessions(
        &self,
        caller: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        self.running_sessions(caller)
    }

    pub(super) fn r_session_activity(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.session_activity(caller, params)
    }

    pub(super) fn r_session_watch(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.session_watch(caller, params)
    }

    pub(super) fn r_ledger_put(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.put(caller, params)
    }

    pub(super) fn r_ledger_remove(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.remove(caller, params)
    }

    pub(super) fn r_ledger_clear(
        &self,
        caller: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        self.clear(caller)
    }

    pub(super) fn r_forget(
        &self,
        caller: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        self.forget(caller)
    }

    pub(super) fn r_grants(
        &self,
        caller: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        Ok(caller.grants_json())
    }

    pub(super) fn r_fs_write(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.files.write(caller, params)
    }

    pub(super) fn r_fs_read(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.files.read(params)
    }

    pub(super) fn r_state(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "state/get" => self.state.get(params),
            "state/put" => self.state.put(params),
            "state/append" => self.state.append(params),
            "state/list" => self.state.list(params),
            _ => self.state.remove(params),
        }
    }

    pub(super) fn r_files(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "fs/list" => self.files.list(caller, params),
            "fs/info" => self.files.info(caller, params),
            "fs/realpath" => self.files.realpath(caller, params),
            "fs/guards" => self.files.guards(),
            "fs/repo_root" => self.files.repo_root(caller, params),
            "fs/instructions" => self.files.instructions(caller, params),
            "fs/mentions" => self.files.mentions(caller, params),
            "fs/resolve" => self.files.resolve(caller, params),
            "fs/scratch" => self.files.scratch(params, files::Scratch::Make),
            "fs/scratch_remove" => self.files.scratch(params, files::Scratch::Remove),
            "fs/scratch_preview" => self.files.scratch(params, files::Scratch::Preview),
            "profile/canonical" => self.files.profile_canonical(caller, params),
            "profile/tree" => self.files.profile_tree(params),
            "profile/project" => self.files.profile_project(caller, params),
            "workspace/openers" => self.files.workspace_openers(),
            "workspace/open" => self.files.workspace_open(caller, params),
            "trust/list" => self.files.trust_list(),
            "trust/set" => self.files.trust_set(caller, params),
            "rules/read" => self.files.rules_read(),
            "rules/write" => self.files.rules_write(params),
            _ => self.files.trust_revoke(caller, params),
        }
    }

    pub(super) fn r_config_get(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        if let Ok(several) = read::<files::Several>("config/get", params) {
            return allow(caller, Grant::ConfigRead)
                .and_then(|()| self.files.config_get_several(&several));
        }
        let section = read::<SectionParams>("config/get", params)
            .ok()
            .and_then(|asked| asked.section);
        if let Some(section) = owner_section(caller, section.as_deref()) {
            return self.files.owner_get(section);
        }
        if section.as_deref() == Some(files::HOST) {
            return allow(caller, Grant::Hosting).and_then(|()| self.files.host_get());
        }
        allow(caller, Grant::ConfigRead).and_then(|()| self.files.config_get(params))
    }

    /// `config/layers`: the configuration's layers and the one written.
    pub(super) fn r_config_layers(
        &self,
        _: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        self.files.config_layers()
    }

    /// `config/change`: ops made in the person's own layer.
    pub(super) fn r_config_change(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        guard_telemetry_switch(caller, params)?;
        self.files.check_named_ops(caller.keep_rule(), params)?;
        // A kept notifier secret takes the destination its entry has before a write by path can move it.
        if let Some(hub) = &self.notices {
            let directory = hub.directory().map_err(|why| (REFUSED, why))?;
            let config = self.loaded_config()?;
            let keeper = settings_sections::Keeper::new(&config, self.section_home());
            notify::before_change(&directory, &keeper, caller.keep_rule(), &Value::Null)?;
        }
        let asked: files::ChangeParams = read("config/change", params)?;
        let touches_host = asked
            .ops
            .iter()
            .any(|op| op.path.first().is_some_and(|key| key == "host"));
        let changed = self.files.config_change(asked)?;
        if touches_host && let Some(Err(why)) = self.publish_extensions() {
            tracing::warn!("the libraries the change names are not served yet: {why}");
        }
        Ok(changed)
    }

    /// `config/advanced`: the tables of canoa.cfg no dedicated page edits, with their schemas and values.
    pub(super) fn r_config_advanced(
        &self,
        _: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        self.files.advanced_list()
    }

    /// `config/advanced_set`: one of those tables or entries made, changed or taken out.
    pub(super) fn r_config_advanced_set(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        guard_telemetry_switch(caller, params)?;
        self.files.check_named_ops(caller.keep_rule(), params)?;
        self.files
            .advanced_set(read("config/advanced_set", params)?)
    }

    /// `telemetry/catalog`, `telemetry/status` and `telemetry/test`.
    pub(super) fn r_telemetry(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "telemetry/catalog" => Ok(crate::telemetry::catalog_answer()),
            "telemetry/status" => Ok(crate::telemetry::status_answer(
                &self.telemetry,
                &self.loaded_config()?,
            )),
            _ => {
                let asked: TelemetryTestParams = read(method, params)?;
                let name = asked.name.as_deref().ok_or_else(|| bad("name is needed"))?;
                Ok(crate::telemetry::test_answer(
                    &self.telemetry,
                    &self.loaded_config()?,
                    name,
                ))
            }
        }
    }

    pub(super) fn r_config_set(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.config_write(caller, params, true)
    }

    pub(super) fn r_config_check(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.config_write(caller, params, false)
    }

    fn config_write(
        &self,
        caller: &Caller,
        params: &Value,
        apply: bool,
    ) -> Result<Value, (i32, String)> {
        let method = if apply { "config/set" } else { "config/check" };
        let asked: SectionParams = read(method, params)?;
        let section = asked.section.as_deref();
        if let Some(section) = owner_section(caller, section) {
            return self.files.owner_set(params, section, apply);
        }
        if section == Some(files::HOST) {
            return allow(caller, Grant::Hosting).and_then(|()| {
                if apply {
                    self.files.check_named_section(caller.keep_rule(), params)?;
                }
                self.files.host_set(params, apply)
            });
        }
        allow(caller, Grant::ConfigWrite)?;
        self.guard_sources(caller, section, params.get("value").unwrap_or(&Value::Null))?;
        if apply
            && section == Some("notifications")
            && let Some(hub) = &self.notices
        {
            let directory = hub.directory().map_err(|why| (REFUSED, why))?;
            let config = self.loaded_config()?;
            let keeper = settings_sections::Keeper::new(&config, self.section_home());
            notify::before_change(&directory, &keeper, caller.keep_rule(), params)?;
        }
        if apply {
            self.files.check_named_section(caller.keep_rule(), params)?;
            let written = self
                .files
                .config_set(params, caller.may(Grant::ConfigWriteSessions));
            if written.is_ok() && section == Some("store") {
                // What the catalogs of a type list is what canoa.cfg says now.
                self.forget_listings();
            }
            written
        } else {
            self.files
                .config_check(params, caller.may(Grant::ConfigWriteSessions))
        }
    }

    pub(super) fn r_config_view(
        &self,
        _: &Caller,
        method: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        let config = self.loaded_config()?;
        Ok(match method {
            "looks/list" => looks::list(&config),
            "profile_items/list" => profile_items::list(&config),
            "panel_tabs/list" => panel_tabs::list(&crate::panel_tabs::TabCatalog::of(&config)),
            "file_viewers/list" => {
                file_viewers::list(&crate::file_viewers::ViewerCatalog::of(&config))
            }
            "providers/registered" => super::params::reply(&providers::registered(&config)),
            _ => super::params::reply(&providers::list(&config)),
        })
    }

    pub(super) fn r_settings_sections(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        // The list of pages is the application's own preferences too, so any key reads it; the pages a provider adds, whose forms
        // hold what the host keeps, are listed only to a key that reads the configuration.
        let asked: SectionListParams = read("settings/sections", params)?;
        let language = asked.language.as_deref().unwrap_or("");
        if caller.may(Grant::ConfigRead) {
            self.loaded_config().map(|config| {
                settings_sections::list(
                    &crate::settings_sections::SectionCatalog::of(&config),
                    true,
                    language,
                )
            })
        } else {
            Ok(settings_sections::list(
                &crate::settings_sections::SectionCatalog::from_registries(Vec::new()),
                false,
                language,
            ))
        }
    }

    pub(super) fn r_section_get(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let config = self.loaded_config()?;
        settings_sections::get(
            &crate::settings_sections::SectionCatalog::of(&config),
            &self.files,
            &settings_sections::Keeper::new(&config, self.section_home()),
            params,
        )
    }

    pub(super) fn r_section_set(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let config = self.loaded_config()?;
        settings_sections::set(
            caller.keep_rule(),
            &crate::settings_sections::SectionCatalog::of(&config),
            &self.files,
            &settings_sections::Keeper::new(&config, self.section_home()),
            params,
        )
    }

    /// `settings/section_input`: one input of a collection's row, asked of the service or layer that owns the collection.
    // typed-boundary: free-form the service's answer is passed on unread; the params are read through `read`
    pub(super) fn r_section_input(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let config = self.loaded_config()?;
        settings_sections::input(
            &crate::settings_sections::SectionCatalog::of(&config),
            caller,
            super::link::current(),
            params,
            &|method, asked| {
                if self
                    .services
                    .as_ref()
                    .is_some_and(|services| services.has_namespace(method))
                {
                    self.services_call(caller, method, asked)
                } else if self
                    .layers
                    .as_ref()
                    .is_some_and(|layers| layers.has_namespace(method))
                {
                    self.layers_call(caller, method, asked)
                } else {
                    Err((super::NO_METHOD, "this host has no such method".to_owned()))
                }
            },
        )
    }

    pub(super) fn r_panel_tabs_tail(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let config = self.loaded_config()?;
        panel_tabs::tail(&crate::panel_tabs::TabCatalog::of(&config), params)
    }

    // typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct on the first line
    pub(super) fn r_panel_tabs_surface(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let config = self.loaded_config()?;
        panel_tabs::surface(&crate::panel_tabs::TabCatalog::of(&config), method, params)
    }

    pub(super) fn r_file_viewers_render(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let config = self.loaded_config()?;
        file_viewers::render(
            &crate::file_viewers::ViewerCatalog::of(&config),
            &self.files,
            params,
        )
    }

    pub(super) fn r_hosting(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let store = self.keys_store()?;
        let own = self.own_keys();
        match method {
            "host/keys" => hosting::keys(store, own.as_ref()),
            "host/accept" => hosting::accept(caller, store, own.as_ref(), params),
            "host/own" => hosting::set_own(store, own.as_ref(), params),
            _ => hosting::revoke(store, own.as_ref(), params),
        }
    }

    pub(super) fn r_which(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        registry::which(params, &crate::sources::program_dirs())
    }

    pub(super) fn r_restart(&self, _: &Caller, _: &str, _: &Value) -> Result<Value, (i32, String)> {
        self.restart_now()
    }

    pub(super) fn r_extension_catalogs(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.extension_catalogs(caller, params)
    }

    pub(super) fn r_content_stat(
        &self,
        _caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.content_stat(params)
    }

    pub(super) fn r_content_list(
        &self,
        _caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.content_list(params)
    }

    pub(super) fn r_content_read(
        &self,
        _caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.content_read(params)
    }

    pub(super) fn r_content_resolve(
        &self,
        _caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.content_resolve(params)
    }

    pub(super) fn r_content_cache(
        &self,
        _caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.content_cache(params)
    }

    pub(super) fn r_content_schemes(
        &self,
        _caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.content_schemes(params)
    }

    pub(super) fn r_store_catalogs(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.store_catalogs(caller, params)
    }

    pub(super) fn r_store_catalog(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.store_catalog(caller, params)
    }

    pub(super) fn r_store_catalog_set(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.store_catalog_set(caller, params)
    }

    pub(super) fn r_providers_switch(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.providers_switch(params)
    }

    pub(super) fn r_extension_act(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "extension/plan" => self.extension_plan(params),
            "extension/apply" => self.extension_apply(params),
            _ => self.extension_remove(params),
        }
    }

    pub(super) fn r_upload(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "upload/put" => self.files.upload_put(caller, params),
            _ => self.files.upload_remove(caller, params),
        }
    }

    pub(super) fn r_overlays(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "overlay/installed" => {
                let asked: InstalledParams = read(method, params)?;
                Ok(reply(&self.overlays.installed(asked.name.as_deref())?))
            }
            "overlay/needs" => {
                let asked: NameParams = read(method, params)?;
                Ok(reply(&self.overlays.needs(&asked.name)?))
            }
            "overlay/updates" => {
                let asked: UpdatesParams = read(method, params)?;
                let refresh = asked.refresh == Some(true);
                if refresh && !caller.may(super::Grant::OverlayWrite) {
                    return Err((
                        super::DENIED,
                        "refresh asks the sources, which takes the overlay.write grant".to_owned(),
                    ));
                }
                Ok(reply(
                    &self.overlays.updates(refresh, self.caches.latest.ttl())?,
                ))
            }
            "overlay/prepare" => {
                let asked: NameParams = read(method, params)?;
                Ok(reply(&self.overlays.prepare(&asked.name)?))
            }
            "overlay/read" => {
                let asked: TokenParams = read(method, params)?;
                Ok(reply(&self.overlays.read(caller, &asked.token)?))
            }
            "catalog/read" => {
                let asked: CatalogReadParams = read(method, params)?;
                Ok(reply(&self.overlays.catalog_read(&asked)?))
            }
            "overlay/check" => {
                let asked: CheckParams = read(method, params)?;
                Ok(reply(&self.overlays.check_in(
                    &self.tree_content(),
                    caller,
                    &asked,
                    &|repo| self.may_read_source(caller, repo),
                )?))
            }
            "overlay/apply" => {
                let asked: ApplyParams = read(method, params)?;
                Ok(reply(&self.overlays.apply(
                    caller,
                    &asked.token,
                    asked.catalog.as_deref(),
                )?))
            }
            "overlay/remove" => {
                let asked: NameParams = read(method, params)?;
                Ok(reply(&self.overlays.remove(&asked.name)?))
            }
            "overlay/discard" => {
                let asked: NameParams = read(method, params)?;
                Ok(reply(&self.overlays.discard(&asked.name)?))
            }
            "catalog/fetch" => {
                let asked: FetchParams = read(method, params)?;
                Ok(reply(&self.overlays.catalog_fetch(&asked, &|repo| {
                    self.may_read_source(caller, repo)
                })?))
            }
            "catalog/remove" => {
                let asked: CatalogRemoveParams = read(method, params)?;
                Ok(reply(&self.overlays.catalog_remove(&asked)?))
            }
            "skill/list" => Ok(reply(&self.overlays.skill_list()?)),
            "skill/read" => {
                let asked: SkillNameParams = read(method, params)?;
                Ok(reply(&self.overlays.skill_read(&asked.name)?))
            }
            "skill/fetch" => {
                let asked: SkillSourceParams = read(method, params)?;
                Ok(reply(&self.overlays.skill_fetch_in(
                    &self.tree_content(),
                    &asked,
                    &|repo| self.may_read_source(caller, repo),
                )?))
            }
            "skill/scan" => {
                let asked: SkillSourceParams = read(method, params)?;
                Ok(reply(&self.overlays.skill_scan_in(
                    &self.tree_content(),
                    &asked,
                    &|repo| self.may_read_source(caller, repo),
                )?))
            }
            "skill/save" => {
                let asked: SaveParams = read(method, params)?;
                Ok(reply(&self.overlays.skill_save(&asked)?))
            }
            "skill/remove" => {
                let asked: SkillNameParams = read(method, params)?;
                Ok(reply(&self.overlays.skill_remove(&asked.name)?))
            }
            "registry/fetch" => self.registry_fetch(caller, params),
            "skill/search" => self.skill_search(params),
            "store/read_ahead" => self
                .overlays
                .read_ahead(caller, params, &|repo| self.may_read_source(caller, repo)),
            "store/contents" => self.registry.contents(caller, params),
            _ => self.registry.put_contents(caller, params),
        }
    }

    pub(super) fn r_network(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "network/fetch" => self.fetch.run(params),
            "network/tunnel" => self.tunnel.run(params),
            _ => Ok(self.client_certificates.list()),
        }
    }

    pub(super) fn r_worktree(
        &self,
        caller: &Caller,
        method: &str,
        request: &Value,
        id: &Value,
    ) -> Vec<u8> {
        self.worktree(caller, method, request, id)
    }

    pub(super) fn r_stores_read(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let stores = self.stores()?;
        stores.trust_from(&self.store_section());
        stores.read(
            method,
            params,
            caller.may(Grant::StorePrograms).then(|| caller.owner()),
        )
    }

    pub(super) fn r_stores_report(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        // Running a program of the user's, and choosing which copy, is the person's; a key reads what is found.
        let runs = params
            .get("probe")
            .is_some_and(|probe| probe != &Value::Bool(false))
            || params.get("pick").is_some_and(|pick| !pick.is_null());
        allow(caller, Grant::StoreRead)?;
        if runs {
            allow(caller, Grant::StorePrograms)?;
        }
        self.r_stores_read(caller, method, params)
    }

    // typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
    pub(super) fn r_stores_source(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        // A model is found by listing its type's models, which is the person's to ask for.
        if params.get("type").is_some_and(|id| !id.is_null()) {
            allow(caller, Grant::StorePrograms)?;
        }
        let stores = self.stores()?;
        stores.trust_from(&self.store_section());
        stores.source_check(params, &self.files)
    }

    pub(super) fn r_stores_programs(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let stores = self.stores()?;
        stores.trust_from(&self.store_section());
        match method {
            "store/models" => stores.models_read(params, &self.files),
            "store/model" => stores.model_act(params, &self.files),
            "store/model_setting" => stores.model_setting(params, &self.files),
            _ => stores.change(method, params),
        }
    }

    pub(super) fn r_stores_jobs(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let stores = self.stores()?;
        stores.trust_from(&self.store_section());
        stores.job_call(caller.owner(), method, params)
    }

    pub(super) fn r_store_index(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.store_index(caller, params)
    }

    pub(super) fn r_history(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "history/export" | "history/move" => self.history_call(method, params),
            "history/portable" => self.history_portable(),
            "history/status" => self.history_status(),
            "history/account" => self.account_move(params),
            "history/stores" | "history/sessions" | "history/test" | "history/copy"
            | "history/delete" | "history/sql" => self.history_places(method, params),
            _ => self.import_call(method, params),
        }
    }

    pub(super) fn r_roles(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "roles/list" => self.roles_list(&crate::options::limits::Endpoints::default()),
            "roles/resolve" => {
                self.roles_resolve(params, &crate::options::limits::Endpoints::default())
            }
            "roles/served" => self.roles_served(params),
            "roles/bind" => self.roles_bind(params),
            "roles/unbind" => self.roles_unbind(params),
            "roles/continue" => self.roles_continue(params),
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    pub(super) fn r_accounts(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let accounts = self.accounts()?;
        if caller.keep_rule() == canoa::destination::Keep::Settings {
            accounts.check_named(method, params)?;
        }
        match method {
            "accounts/add" | "accounts/login" => {
                accounts.begin(&self.sign_ins, caller, method, params)
            }
            "accounts/sign_ins" => {
                let super::sign_ins::ListParams { watch } = read(method, params)?;
                if watch == Some(true) {
                    return Err((
                        REFUSED,
                        "watching the sign-ins needs a link that can carry what they say"
                            .to_owned(),
                    ));
                }
                Ok(reply(&super::sign_ins::Listed {
                    sign_ins: self.sign_ins.list(caller, false),
                    watching: false,
                }))
            }
            "accounts/sign_in_answer" => {
                let super::sign_ins::AnswerParams { id, answer } = read(method, params)?;
                let answer = Value::Object(
                    super::typed_wire::Settings::given(Some(&answer))
                        .map_err(|_| (BAD_PARAMS, "the answer cannot be read".to_owned()))?
                        .0,
                );
                Ok(reply(&self.sign_ins.answer(caller, &id, &answer)?))
            }
            "accounts/sign_in_cancel" => {
                let super::sign_ins::CancelParams { id } = read(method, params)?;
                Ok(reply(&self.sign_ins.cancel(caller, &id)?))
            }
            _ => {
                if method == "pools/turn" {
                    crate::run::readings::through_any(self.seats.as_ref(), || {
                        accounts.call(method, params)
                    })
                } else {
                    accounts.call(method, params)
                }
            }
        }
    }

    /// `routes/list`, `routes/test`, `routes/unlock` and `routes/lock`: the methods that depend on the connection they came on.
    // typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
    pub(super) fn r_route_unlock(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let accounts = self.accounts()?;
        let config = accounts.config()?;
        match method {
            "routes/list" => Ok(super::route_unlock::list(
                &config,
                &crate::network::routes::RouteCatalog::of(&config),
                caller,
            )),
            "routes/test" => super::route_unlock::test(
                &config,
                &crate::network::routes::RouteCatalog::of(&config),
                caller,
                params,
            ),
            "routes/unlock" => super::route_unlock::unlock(
                &config,
                &crate::network::routes::RouteCatalog::of(&config),
                caller,
                params,
            ),
            "routes/lock" => super::route_unlock::lock(caller, params),
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    // typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
    pub(super) fn r_environments(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let accounts = self.accounts()?;
        let config = accounts.config()?;
        let store = crate::config_store::LayeredStore::of(accounts.layers());
        // What canoa.cfg names now, which may be more than the host was started with.
        let environments = crate::environments::Environments::of(&config);
        match method {
            "environments/list" => Ok(super::environments::list(
                &environments,
                self.terminals.environments().map(AsRef::as_ref),
                &config,
            )),
            "environments/offers" => Ok(super::environments::offers(&environments)),
            "environments/set" => {
                if caller.keep_rule() == canoa::destination::Keep::Settings {
                    super::environments::check_named(&config, params)?;
                }
                super::environments::set(&environments, &store, &config, params)
            }
            "environments/remove" => super::environments::remove(&store, &config, params),
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    // typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the request names no member
    pub(super) fn r_assistant(
        &self,
        _: &Caller,
        method: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "assistant/info" => Ok(reply(&self.assistant_info()?)),
            "assistant/open" => Ok(reply(&self.assistant_open()?)),
            _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
        }
    }

    pub(super) fn r_schedules(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        use crate::schedules::Refused;
        let schedules = self
            .schedules()
            .ok_or((REFUSED, "this host keeps no scheduled tasks".to_owned()))?;
        schedules.call(method, params).map_err(|(why, message)| {
            (
                match why {
                    Refused::BadParams => super::BAD_PARAMS,
                    Refused::NotFound => super::NOT_FOUND,
                    Refused::Failed => REFUSED,
                },
                message,
            )
        })
    }

    /// A control method of a service's namespace, once the key's grant is checked.
    pub(super) fn services_call(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        use crate::services::Failure;
        let services = self
            .services
            .as_ref()
            .ok_or((super::NO_METHOD, "this host has no such method".to_owned()))?;
        let mut verified;
        let params = if matches!(
            method,
            "mail/edit" | "mail/add" | "proxy/edit" | "proxy/add"
        ) {
            verified = params.clone();
            if let Some(values) = verified.as_object_mut() {
                values.insert(
                    "may_keep_at_destination".to_owned(),
                    Value::Bool(caller.may(Grant::Secrets)),
                );
            }
            &verified
        } else {
            params
        };
        services.control(method, params).map_err(|(why, message)| {
            (
                match why {
                    Failure::NoMethod => super::NO_METHOD,
                    Failure::BadParams => super::BAD_PARAMS,
                    Failure::NotFound => super::NOT_FOUND,
                    Failure::Refused => super::REFUSED,
                },
                message,
            )
        })
    }

    /// A control method of a layer's namespace, once the key's grant is checked.
    pub(super) fn layers_call(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        use crate::services::Failure;
        let layers = self
            .layers
            .as_ref()
            .ok_or((super::NO_METHOD, "this host has no such method".to_owned()))?;
        self.allow_layer(caller, layers, method)?;
        layers.control(method, params).map_err(|(why, message)| {
            (
                match why {
                    Failure::NoMethod => super::NO_METHOD,
                    Failure::BadParams => super::BAD_PARAMS,
                    Failure::NotFound => super::NOT_FOUND,
                    Failure::Refused => super::REFUSED,
                },
                message,
            )
        })
    }

    pub(super) fn r_usage(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        match method {
            "usage/read" => usage_read::call(
                self.accounts()?,
                self.usage.as_deref(),
                self.seats.as_deref(),
                &self.usage_cache,
                params,
            ),
            _ => self.usage_call(method, params),
        }
    }

    pub(super) fn r_limits(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let rules = self
            .usage
            .as_ref()
            .and_then(|log| log.rules())
            .ok_or((REFUSED, "this host keeps no usage records".to_owned()))?;
        // A page that just wrote a limit asks what stands, so what the file holds is read now and not after the table's few seconds.
        rules.reload();
        match method {
            "limits/allow" => {
                let asked: LimitAllowParams = read(method, params)?;
                let name = asked
                    .name
                    .as_deref()
                    .ok_or_else(|| bad("name is missing or not text"))?;
                rules
                    .allow(name, asked.session.as_deref())
                    .map_err(|why| (NOT_FOUND, why))?;
                Ok(reply(&Typed(LimitAllowed { ok: true })))
            }
            _ => {
                let readings = rules.state();
                Ok(reply(&Typed(LimitState {
                    limits: readings.iter().map(crate::limits::Reading::row).collect(),
                })))
            }
        }
    }

    pub(super) fn r_options_choices(
        &self,
        caller: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        choices::call(self.accounts()?, caller, params)
    }

    pub(super) fn r_kb(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        kb_offers::call(
            self.accounts.as_ref(),
            self.assist.as_ref(),
            self.stores().ok().as_deref(),
            caller,
            method,
            params,
        )
    }

    // typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct on the first line
    pub(super) fn r_assist_voice(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        assist_voice::call(
            self.accounts.as_ref(),
            self.assist.as_ref(),
            self.stores().ok().as_deref(),
            &self.assist_streams,
            caller,
            method,
            params,
        )
    }

    pub(super) fn r_discover(
        &self,
        _: &Caller,
        _: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        discover::nearby(params)
    }

    pub(super) fn r_speech_offers(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        speech_offers::call(
            caller,
            &self.files,
            &speech_offers::Lend::new(self.accounts.as_ref(), self.stores().ok().as_deref()),
            method,
            params,
        )
    }

    pub(super) fn r_say(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.say.call(
            caller,
            &self.files,
            &speech_offers::Lend::new(self.accounts.as_ref(), self.stores().ok().as_deref()),
            self.stores().ok().as_deref(),
            method,
            params,
        )
    }

    pub(super) fn r_speech(
        &self,
        caller: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        self.speech.call(
            caller,
            &self.files,
            &speech_offers::Lend::new(self.accounts.as_ref(), self.stores().ok().as_deref()),
            method,
            params,
        )
    }

    pub(super) fn r_shell_list(
        &self,
        _: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        // The shells a terminal could start, and which one each agent is told to use: for a key that may open a terminal
        // or read what programs are installed here (their paths are in `store/report` too).
        // The agents are `providers/list`'s own, so this page lists exactly the ones that page does.
        let agents = self
            .loaded_config()
            .map(|config| providers::agents(&config))
            .unwrap_or_default();
        Ok(self.shells.report(&crate::shells::Lookup::here(), &agents))
    }

    pub(super) fn r_notify(
        &self,
        _: &Caller,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let hub = self.notices.as_ref();
        match method {
            "notify/events" => notify::events_of(hub),
            "notify/test" => notify::test(hub, params),
            "notify/keep" => {
                let config = self.loaded_config()?;
                notify::keep(
                    hub,
                    &settings_sections::Keeper::new(&config, self.section_home()),
                    params,
                )
            }
            _ => {
                let config = self.loaded_config()?;
                notify::notifiers(
                    hub,
                    self.files.config_store(),
                    Some(&settings_sections::Keeper::new(
                        &config,
                        self.section_home(),
                    )),
                )
            }
        }
    }

    pub(super) fn r_needs_output_link(
        &self,
        _: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        Err((
            REFUSED,
            "this needs a link that can carry its output".to_owned(),
        ))
    }

    pub(super) fn r_needs_progress_link(
        &self,
        _: &Caller,
        _: &str,
        _: &Value,
    ) -> Result<Value, (i32, String)> {
        Err((
            REFUSED,
            "this needs a link that can carry its progress".to_owned(),
        ))
    }

    /// The `[store]` table every layer of canoa.cfg says together (the installed copy, the system's file, the person's own), or null.
    pub(crate) fn store_section(&self) -> Value {
        self.files.effective_store()
    }

    /// `[store]` as each layer of the configuration holds it, for the rows that say where an entry comes from.
    pub(crate) fn store_layers(&self) -> Vec<crate::store::layers::StoreLayer> {
        self.files.layered_section("store")
    }

    /// A key that does not hold `hosting` may not write a section that names code the file did not: a `[notifications]`
    /// notifier's library or script, an `[overlays]` folder, or a `[store]` catalog generator, since `command` runs a program
    /// as the person and an extension's generator is code the host loaded, so choosing one is the same trust as naming a
    /// library.
    // typed-boundary: free-form configuration values are compared as written, including provider-specific settings
    fn guard_sources(
        &self,
        caller: &Caller,
        section: Option<&str>,
        wanted: &Value,
    ) -> Result<(), (i32, String)> {
        if caller.may(Grant::Hosting) {
            return Ok(());
        }
        match section {
            Some("store")
                if crate::store::catalogs::names_new_source(&self.store_section(), wanted) =>
            {
                Err((
                    DENIED,
                    "a catalog made by a generator, which may run a program, takes the hosting grant"
                        .to_owned(),
                ))
            }
            Some("overlays") => {
                let held = self.files.section_value("overlays").ok().flatten();
                let held = Overlays::deserialize(held.unwrap_or(Value::Null)).unwrap_or_default();
                if names_new_folder(&held, &Overlays::deserialize(wanted).unwrap_or_default()) {
                    return Err((
                        DENIED,
                        "an overlay read from a folder runs what the folder holds: a new or changed dir, or its pin \
                         changed or removed, takes the hosting grant"
                            .to_owned(),
                    ));
                }
                Ok(())
            }
            Some("notifications") => {
                let held = self.files.section_value("notifications").ok().flatten();
                let held = NotifierOrigins::deserialize(held.unwrap_or(Value::Null))
                    .unwrap_or_default()
                    .notifiers;
                // A table that does not read may name code all the same, so it is not let through.
                let names_code = !wanted.is_null()
                    && NotifierOrigins::deserialize(wanted).map_or(true, |wanted| {
                        wanted
                            .notifiers
                            .iter()
                            .any(|(name, origin)| origin.is_new_beside(held.get(name)))
                    });
                if names_code {
                    return Err((
                        DENIED,
                        "a notifier loaded from a library or a script takes the hosting grant"
                            .to_owned(),
                    ));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The content sources and generators this host offers: the built-in ones, and those of the extensions it loaded.
    pub(crate) fn content_sources(&self) -> crate::store::sources::Sources {
        self.stores().map_or_else(
            |_| crate::store::sources::Sources::built_in(),
            |stores| stores.sources(),
        )
    }

    /// The registry a tree of files is read through: the schemes the host's extensions register as well as the built-in ones, with
    /// the `git+` schemes fetching as the overlay store does.
    pub(crate) fn tree_content(&self) -> crate::content::Content {
        self.content_sources()
            .content()
            .clone()
            .git_through(&self.overlays)
    }

    /// `registry/fetch`: the person running the host reads any registry; a key reads the official one and those canoa.cfg lists.
    fn registry_fetch(&self, caller: &Caller, params: &Value) -> Result<Value, (i32, String)> {
        let bases = match caller {
            Caller::Owner | Caller::Peer { own: true, .. } => None,
            Caller::Peer { .. } => Some(registry::listed_bases(&self.store_section())),
        };
        self.registry.fetch(params, bases.as_deref())
    }

    /// A worktree request, answered by the rule an entry's clients have, over the roots this caller may use: the whole machine
    /// for the owner, and for a key the working roots of the entries it may use. Every other check of a worktree stands.
    fn worktree(&self, caller: &Caller, method: &str, request: &Value, id: &Value) -> Vec<u8> {
        if let Err((code, message)) = allow(caller, Grant::Worktree) {
            return error_line(id, code, &message);
        }
        let roots = match caller {
            Caller::Owner | Caller::Peer { own: true, .. } => whole_machine(),
            Caller::Peer { id: key, .. } => self
                .entries
                .iter()
                .filter(|entry| {
                    entry
                        .peers
                        .as_ref()
                        .is_none_or(|peers| peers.iter().any(|peer| peer == key))
                })
                .flat_map(|entry| entry.roots.iter().cloned())
                .collect(),
        };
        let mut asked = request.clone();
        asked["method"] = Value::String(format!("_canoa/{method}"));
        let bytes = serde_json::to_vec(&asked).unwrap_or_default();
        let rule = Worktrees::new(roots, true).with_limits(self.worktrees);
        let rule = if caller.is_owner() {
            rule.for_person()
        } else {
            rule
        };
        rule.answer(&bytes)
            .unwrap_or_else(|| error_line(id, BAD_PARAMS, "that request cannot be answered"))
    }
}

/// An `[overlays]` table, by name.
type Overlays = BTreeMap<String, OverlayEntry>;

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum OverlayEntry {
    Table(Box<FolderKeys>),
    Other(serde::de::IgnoredAny),
}

/// What of an `[overlays]` entry decides the folder it reads. The values are compared and never read, so one of any type
/// counts; a null member is one the file will not have.
#[derive(serde::Deserialize)]
struct FolderKeys {
    dir: Option<Value>,
    source: Option<Value>,
    pin: Option<Value>,
}

impl OverlayEntry {
    /// The entry when it is read from a folder: a table with a `dir` and no `source`.
    fn folder(&self) -> Option<&FolderKeys> {
        match self {
            Self::Table(keys) if keys.dir.is_some() && keys.source.is_none() => Some(keys),
            _ => None,
        }
    }
}

/// Whether the table `wanted` reads a folder that `held` does not let it: a folder under a name that had none, another
/// `dir`, or a `pin` that `held` has and `wanted` changes or drops.
fn names_new_folder(held: &Overlays, wanted: &Overlays) -> bool {
    wanted
        .iter()
        .filter_map(|(name, entry)| Some((name, entry.folder()?)))
        .any(|(name, entry)| {
            held.get(name)
                .and_then(OverlayEntry::folder)
                .filter(|before| before.dir == entry.dir)
                .is_none_or(|before| before.pin.is_some() && before.pin != entry.pin)
        })
}

/// Every place on this computer a path can start: `/`, or each drive that is there.
pub(super) fn whole_machine() -> Vec<PathBuf> {
    if cfg!(windows) {
        ('A'..='Z')
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .filter(|drive| drive.exists())
            .collect()
    } else {
        vec![PathBuf::from("/")]
    }
}

/// The name a config section request supplies.
#[derive(FromValue)]
struct SectionParams {
    section: Option<String>,
}

#[derive(FromValue)]
struct SectionListParams {
    language: Option<String>,
}

#[derive(FromValue)]
struct TelemetryTestParams {
    name: Option<String>,
}

#[derive(FromValue)]
struct LimitAllowParams {
    name: Option<String>,
    session: Option<String>,
}

#[derive(ToValue)]
struct LimitAllowed {
    ok: bool,
}

#[derive(ToValue)]
struct LimitState<'a> {
    limits: Vec<crate::limits::ReadingRow<'a>>,
}

/// Whether `path`, the keys of a write from the top, sets `enabled` or `acknowledged` of `[host.telemetry]`, or the table whole.
fn path_sets_telemetry_switch(path: Option<&Value>, value: Option<&Value>) -> bool {
    let keys: Vec<&str> = path
        .and_then(Value::as_array)
        .map(|keys| keys.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    match keys.as_slice() {
        ["host"] => value
            .and_then(Value::as_object)
            .is_some_and(|host| host.contains_key("telemetry")),
        ["host", "telemetry"] => true,
        ["host", "telemetry", key, ..] => matches!(*key, "enabled" | "acknowledged"),
        _ => false,
    }
}

/// Turning export on and accepting the list of what is recorded are the person's own, on their own link: a paired key is refused.
pub(super) fn guard_telemetry_switch(caller: &Caller, params: &Value) -> Result<(), (i32, String)> {
    if caller.is_owner() {
        return Ok(());
    }
    let touches = path_sets_telemetry_switch(params.get("path"), params.get("value"))
        || params
            .get("ops")
            .and_then(Value::as_array)
            .is_some_and(|ops| {
                ops.iter()
                    .any(|op| path_sets_telemetry_switch(op.get("path"), op.get("value")))
            });
    if touches {
        return Err((
            DENIED,
            format!(
                "only the person running this host turns telemetry export on or accepts what it records{}",
                super::grants::NOT_OWN_KEY
            ),
        ));
    }
    Ok(())
}

/// The table a request names when it is one only the app this host runs in edits and the caller is that app.
fn owner_section<'a>(caller: &Caller, section: Option<&'a str>) -> Option<&'a str> {
    let section = section?;
    (caller.is_owner() && files::OWNER_SECTIONS.contains(&section)).then_some(section)
}
