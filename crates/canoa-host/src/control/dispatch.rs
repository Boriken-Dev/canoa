//! The control channel's grant-checked route table and JSON-RPC dispatch.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "JSON answers are std's"
)]

use serde_json::{Value, json};

use super::grants::NOT_OWN_KEY;
use super::{Caller, Control, DENIED, Grant, NO_METHOD, NOT_JSON, REFUSED, allow, error_line};

#[derive(Clone, Copy)]
pub(super) enum Access {
    Open,
    Require(Grant),
    All(&'static [Grant]),
    Any(&'static [Grant]),
    Owner(&'static str),
    Dynamic(
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "checked against GRANT_SPECS in tests")
        )]
        &'static [Grant],
    ),
}

impl Access {
    pub(super) fn check(self, caller: &Caller) -> Result<(), (i32, String)> {
        match self {
            Self::Open | Self::Dynamic(_) => Ok(()),
            Self::Require(grant) => allow(caller, grant),
            Self::All(grants) => {
                for &grant in grants {
                    allow(caller, grant)?;
                }
                Ok(())
            }
            Self::Any(grants) => {
                if grants.iter().any(|&grant| caller.may(grant)) {
                    Ok(())
                } else if let Some(&last) = grants.last() {
                    allow(caller, last)
                } else {
                    Ok(())
                }
            }
            Self::Owner(message) => {
                if caller.is_owner() {
                    Ok(())
                } else {
                    Err((DENIED, format!("{message}{NOT_OWN_KEY}")))
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn mentions(self, grant: Grant) -> bool {
        match self {
            Self::Open | Self::Owner(_) => false,
            Self::Require(held) => held == grant,
            Self::All(list) | Self::Any(list) | Self::Dynamic(list) => list.contains(&grant),
        }
    }
}

type RpcHandler = fn(&Control, &Caller, &str, &Value) -> Result<Value, (i32, String)>;
type RawHandler = fn(&Control, &Caller, &str, &Value, &Value) -> Vec<u8>;

#[derive(Clone, Copy)]
enum Handler {
    Rpc(RpcHandler),
    Raw(RawHandler),
}

#[derive(Clone, Copy)]
pub(super) struct Route {
    pub(super) method: &'static str,
    pub(super) access: Access,
    handler: Handler,
}

const fn rpc(method: &'static str, access: Access, handler: RpcHandler) -> Route {
    Route {
        method,
        access,
        handler: Handler::Rpc(handler),
    }
}

const fn raw(method: &'static str, access: Access, handler: RawHandler) -> Route {
    Route {
        method,
        access,
        handler: Handler::Raw(handler),
    }
}

macro_rules! typed {
    ($method:expr, $access:expr, $handler:expr) => {
        rpc($method, $access, |control, caller, method, params| {
            let asked = super::params::read(method, params)?;
            let answer = ($handler)(control, caller, asked)?;
            Ok(super::params::reply(&answer))
        })
    };
}

macro_rules! typed_no_params {
    ($method:expr, $access:expr, $handler:expr) => {
        rpc($method, $access, |control, caller, _, _| {
            let answer = ($handler)(control, caller)?;
            Ok(super::params::reply(&answer))
        })
    };
}

const OWNER_KEYS_MSG: &str = "only the person's own devices say which keys are the person's own";
const OWNER_NETWORK_MSG: &str =
    "only the person running this host sends requests through its network";
const OWNER_PUBLISH_MSG: &str = "only the person running this host commits, pushes or opens a pull request with their own git and gh";
const OWNER_SCHEDULES_MSG: &str =
    "only the person running this host sets what it runs on a schedule, which runs as them";
const OWNER_TELEMETRY_MSG: &str =
    "only the person running this host reads what it exports or sends a test record";
const OWNER_HISTORY_MSG: &str =
    "only the person running this host reads, moves, copies or deletes a recorded session";
const OWNER_ASSISTANT_MSG: &str =
    "only the person running this host opens their assistant, whose conversation is theirs alone";
const OWNER_LIMITS_MSG: &str = "only the person running this host lets a turn through a limit";

/// Dispatch table mapping control RPC method names to required grants and handlers.
pub(super) static ROUTES: &[Route] = &[
    typed!(
        "ledger/list",
        Access::Require(Grant::LedgerRead),
        |c: &Control, caller: &Caller, asked| c.list(caller, asked)
    ),
    typed_no_params!(
        "sessions/running",
        Access::Require(Grant::LedgerRead),
        |c: &Control, caller: &Caller| Ok(c.running_sessions(caller))
    ),
    typed!(
        "sessions/activity",
        Access::Require(Grant::LedgerRead),
        |c: &Control, caller: &Caller, asked| Ok(c.session_activity(caller, asked))
    ),
    rpc(
        "sessions/watch",
        Access::Require(Grant::SessionsWatch),
        Control::r_session_watch,
    ),
    typed!(
        "ledger/put",
        Access::Require(Grant::LedgerWrite),
        |c: &Control, caller: &Caller, asked| c.put(caller, asked)
    ),
    typed!(
        "ledger/remove",
        Access::Require(Grant::LedgerWrite),
        |c: &Control, caller: &Caller, asked| c.remove(caller, asked)
    ),
    typed_no_params!(
        "ledger/clear",
        Access::Require(Grant::LedgerWrite),
        |c: &Control, caller: &Caller| c.clear(caller)
    ),
    typed_no_params!(
        "peer/forget",
        Access::Open,
        |c: &Control, caller: &Caller| c.forget(caller)
    ),
    typed_no_params!(
        "host/grants",
        Access::Open,
        |_: &Control, caller: &Caller| Ok(caller.grants())
    ),
    rpc("fs/read", Access::Require(Grant::Files), Control::r_fs_read),
    rpc(
        "fs/write",
        Access::All(&[Grant::Files, Grant::FilesWrite]),
        Control::r_fs_write,
    ),
    typed!(
        "state/get",
        Access::Require(Grant::State),
        |c: &Control, _: &Caller, asked| c.state.get(asked)
    ),
    typed!(
        "state/put",
        Access::Require(Grant::State),
        |c: &Control, _: &Caller, asked| c.state.put(asked)
    ),
    typed!(
        "state/append",
        Access::Require(Grant::State),
        |c: &Control, _: &Caller, asked| c.state.append(asked)
    ),
    typed!(
        "state/list",
        Access::Require(Grant::State),
        |c: &Control, _: &Caller, asked| c.state.list(asked)
    ),
    typed!(
        "state/remove",
        Access::Require(Grant::State),
        |c: &Control, _: &Caller, asked| c.state.remove(asked)
    ),
    rpc("fs/list", Access::Require(Grant::Folders), Control::r_files),
    rpc("fs/info", Access::Require(Grant::Folders), Control::r_files),
    rpc(
        "fs/realpath",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/guards",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/repo_root",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/instructions",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/mentions",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/resolve",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/scratch",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/scratch_remove",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "fs/scratch_preview",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "profile/project",
        Access::Require(Grant::Folders),
        Control::r_files,
    ),
    rpc(
        "workspace/openers",
        Access::Require(Grant::WorkspaceOpen),
        Control::r_files,
    ),
    rpc(
        "workspace/open",
        Access::Require(Grant::WorkspaceOpen),
        Control::r_files,
    ),
    rpc(
        "profile/canonical",
        Access::Require(Grant::OverlayRead),
        Control::r_files,
    ),
    rpc(
        "profile/tree",
        Access::Require(Grant::OverlayRead),
        Control::r_files,
    ),
    rpc(
        "trust/list",
        Access::Require(Grant::ConfigRead),
        Control::r_files,
    ),
    rpc(
        "trust/set",
        Access::Require(Grant::ConfigWriteSessions),
        Control::r_files,
    ),
    rpc(
        "rules/read",
        Access::Require(Grant::ConfigRead),
        Control::r_files,
    ),
    rpc(
        "rules/write",
        Access::Require(Grant::ConfigWriteSessions),
        Control::r_files,
    ),
    rpc(
        "trust/revoke",
        Access::Require(Grant::ConfigWrite),
        Control::r_files,
    ),
    rpc(
        "config/get",
        Access::Dynamic(&[Grant::ConfigRead, Grant::Hosting]),
        Control::r_config_get,
    ),
    rpc(
        "config/set",
        Access::Dynamic(&[
            Grant::ConfigWrite,
            Grant::Hosting,
            Grant::ConfigWriteSessions,
        ]),
        Control::r_config_set,
    ),
    rpc(
        "config/check",
        Access::Dynamic(&[
            Grant::ConfigWrite,
            Grant::Hosting,
            Grant::ConfigWriteSessions,
        ]),
        Control::r_config_check,
    ),
    rpc(
        "config/layers",
        Access::Require(Grant::Hosting),
        Control::r_config_layers,
    ),
    rpc(
        "config/change",
        Access::Require(Grant::Hosting),
        Control::r_config_change,
    ),
    rpc(
        "config/advanced",
        Access::Require(Grant::Hosting),
        Control::r_config_advanced,
    ),
    rpc(
        "config/advanced_set",
        Access::Require(Grant::Hosting),
        Control::r_config_advanced_set,
    ),
    typed_no_params!(
        "looks/list",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| Ok(super::looks::list(&c.loaded_config()?))
    ),
    typed_no_params!(
        "profile_items/list",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| Ok(super::profile_items::list(&c.loaded_config()?))
    ),
    rpc(
        "settings/sections",
        Access::Dynamic(&[Grant::ConfigRead]),
        Control::r_settings_sections,
    ),
    rpc(
        "settings/section_get",
        Access::Require(Grant::ConfigRead),
        Control::r_section_get,
    ),
    rpc(
        "settings/section_set",
        Access::Require(Grant::ConfigWrite),
        Control::r_section_set,
    ),
    rpc(
        "settings/section_input",
        Access::Require(Grant::ServicesSetup),
        Control::r_section_input,
    ),
    typed_no_params!(
        "panel_tabs/list",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| Ok(super::panel_tabs::list(&crate::panel_tabs::TabCatalog::of(
            &c.loaded_config()?
        )))
    ),
    typed!(
        "panel_tabs/tail",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| super::panel_tabs::tail(
            &crate::panel_tabs::TabCatalog::of(&c.loaded_config()?),
            asked
        )
    ),
    typed!(
        "panel_tabs/render",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| super::panel_tabs::render(
            &crate::panel_tabs::TabCatalog::of(&c.loaded_config()?),
            asked
        )
    ),
    typed!(
        "panel_tabs/act",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| super::panel_tabs::act(
            &crate::panel_tabs::TabCatalog::of(&c.loaded_config()?),
            asked
        )
    ),
    typed_no_params!(
        "file_viewers/list",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| Ok(super::file_viewers::list(
            &crate::file_viewers::ViewerCatalog::of(&c.loaded_config()?)
        ))
    ),
    typed!(
        "file_viewers/render",
        Access::Require(Grant::Files),
        |c: &Control, _: &Caller, asked| super::file_viewers::render(
            &crate::file_viewers::ViewerCatalog::of(&c.loaded_config()?),
            &c.files,
            asked
        )
    ),
    typed_no_params!(
        "providers/list",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| Ok(super::providers::list(&c.loaded_config()?))
    ),
    typed_no_params!(
        "providers/registered",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| Ok(super::providers::registered(&c.loaded_config()?))
    ),
    typed!(
        "providers/switch",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| c.providers_switch(asked)
    ),
    rpc(
        "providers/source_settings",
        Access::Require(Grant::Hosting),
        Control::r_providers_source_settings,
    ),
    typed_no_params!(
        "host/keys",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller| c.host_keys()
    ),
    typed!(
        "host/accept",
        Access::Require(Grant::Hosting),
        |c: &Control, caller: &Caller, asked| c.host_accept(caller, asked)
    ),
    typed!(
        "host/own",
        Access::Owner(OWNER_KEYS_MSG),
        |c: &Control, _: &Caller, asked| c.host_own(asked)
    ),
    typed!(
        "host/revoke",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| c.host_revoke(asked)
    ),
    typed!(
        "host/which",
        Access::Require(Grant::StoreRead),
        |_: &Control, _: &Caller, asked| super::registry::which(
            asked,
            &crate::sources::program_dirs()
        )
    ),
    typed_no_params!(
        "host/restart",
        Access::Require(Grant::HostRestart),
        |c: &Control, _: &Caller| c.restart_now()
    ),
    rpc(
        "extension/catalogs",
        Access::Dynamic(&[Grant::OverlayRead, Grant::OverlayWrite]),
        Control::r_extension_catalogs,
    ),
    typed!(
        "content/stat",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| c.content_stat(&asked)
    ),
    typed!(
        "content/list",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| c.content_list(asked)
    ),
    typed!(
        "content/read",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| c.content_read(&asked)
    ),
    typed!(
        "content/resolve",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| c.content_resolve(&asked)
    ),
    typed!(
        "content/cache",
        Access::Require(Grant::Hosting),
        |c: &Control, _: &Caller, asked| c.content_cache(&asked)
    ),
    typed_no_params!(
        "content/schemes",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| Ok(c.content_schemes())
    ),
    typed!(
        "store/catalogs",
        Access::Dynamic(&[Grant::OverlayRead]),
        |c: &Control, caller: &Caller, asked| c.store_catalogs(caller, asked)
    ),
    rpc(
        "store/catalog",
        Access::Require(Grant::OverlayWrite),
        Control::r_store_catalog,
    ),
    typed!(
        "store/catalog_set",
        Access::Require(Grant::ConfigWrite),
        |c: &Control, caller: &Caller, asked| c.store_catalog_set(caller, asked)
    ),
    rpc(
        "extension/plan",
        Access::Require(Grant::Hosting),
        Control::r_extension_act,
    ),
    rpc(
        "extension/apply",
        Access::Require(Grant::Hosting),
        Control::r_extension_act,
    ),
    rpc(
        "extension/remove",
        Access::Require(Grant::Hosting),
        Control::r_extension_act,
    ),
    rpc(
        "upload/put",
        Access::Require(Grant::Upload),
        Control::r_upload,
    ),
    rpc(
        "upload/remove",
        Access::Require(Grant::Upload),
        Control::r_upload,
    ),
    typed!(
        "overlay/installed",
        Access::Require(Grant::OverlayRead),
        |c: &Control, _: &Caller, asked: super::overlays::rows::InstalledParams| c
            .overlays
            .installed(asked.name.as_deref())
    ),
    typed!(
        "overlay/updates",
        Access::Require(Grant::OverlayRead),
        |c: &Control, caller: &Caller, asked| c.overlay_updates(caller, &asked)
    ),
    typed!(
        "overlay/needs",
        Access::All(&[Grant::OverlayRead, Grant::StorePrograms]),
        |c: &Control, _: &Caller, asked: super::overlays::rows::NameParams| c
            .overlays
            .needs(&asked.name)
    ),
    typed!(
        "overlay/prepare",
        Access::All(&[Grant::OverlayWrite, Grant::StorePrograms]),
        |c: &Control, _: &Caller, asked: super::overlays::rows::NameParams| c
            .overlays
            .prepare(&asked.name)
    ),
    typed!(
        "overlay/read",
        Access::Require(Grant::OverlayRead),
        |c: &Control, caller: &Caller, asked: super::overlays::rows::TokenParams| c
            .overlays
            .read(caller, &asked.token)
    ),
    typed!(
        "catalog/read",
        Access::Require(Grant::OverlayRead),
        |c: &Control, _: &Caller, asked: super::overlays::rows::CatalogReadParams| c
            .overlays
            .catalog_read(&asked)
    ),
    typed_no_params!(
        "skill/list",
        Access::Require(Grant::OverlayRead),
        |c: &Control, _: &Caller| c.overlays.skill_list()
    ),
    typed!(
        "skill/read",
        Access::Require(Grant::OverlayRead),
        |c: &Control, _: &Caller, asked: super::overlays::rows::SkillNameParams| c
            .overlays
            .skill_read(&asked.name)
    ),
    typed!(
        "store/contents",
        Access::Require(Grant::OverlayRead),
        |c: &Control, caller: &Caller, asked| c.registry.contents(caller, asked)
    ),
    typed!(
        "store/contents_put",
        Access::Require(Grant::OverlayRead),
        |c: &Control, caller: &Caller, asked| c.registry.put_contents(caller, asked)
    ),
    typed!(
        "overlay/check",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, caller: &Caller, asked: super::overlays::rows::CheckParams| c
            .overlays
            .check_in(&c.tree_content(), caller, &asked, &|repo| {
                c.may_read_source(caller, repo)
            })
    ),
    typed!(
        "overlay/apply",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, caller: &Caller, asked: super::overlays::rows::ApplyParams| c.overlays.apply(
            caller,
            &asked.token,
            asked.catalog.as_deref()
        )
    ),
    typed!(
        "overlay/remove",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, _: &Caller, asked: super::overlays::rows::NameParams| c
            .overlays
            .remove(&asked.name)
    ),
    typed!(
        "overlay/discard",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, _: &Caller, asked: super::overlays::rows::NameParams| c
            .overlays
            .discard(&asked.name)
    ),
    typed!(
        "catalog/fetch",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, caller: &Caller, asked: super::overlays::rows::FetchParams| c
            .overlays
            .catalog_fetch(&asked, &|repo| c.may_read_source(caller, repo))
    ),
    typed!(
        "catalog/remove",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, _: &Caller, asked: super::overlays::rows::CatalogRemoveParams| c
            .overlays
            .catalog_remove(&asked)
    ),
    typed!(
        "skill/fetch",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, caller: &Caller, asked: super::overlays::rows::SkillSourceParams| c
            .overlays
            .skill_fetch_in(&c.tree_content(), &asked, &|repo| {
                c.may_read_source(caller, repo)
            })
    ),
    typed!(
        "skill/scan",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, caller: &Caller, asked: super::overlays::rows::SkillSourceParams| c
            .overlays
            .skill_scan_in(&c.tree_content(), &asked, &|repo| {
                c.may_read_source(caller, repo)
            })
    ),
    typed!(
        "skill/save",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, _: &Caller, asked: super::overlays::rows::SaveParams| c
            .overlays
            .skill_save(&asked)
    ),
    typed!(
        "skill/remove",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, _: &Caller, asked: super::overlays::rows::SkillNameParams| c
            .overlays
            .skill_remove(&asked.name)
    ),
    typed!(
        "registry/fetch",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, caller: &Caller, asked| c.registry_fetch(caller, asked)
    ),
    typed!(
        "skill/search",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, _: &Caller, asked| c.skill_search(asked)
    ),
    typed!(
        "store/read_ahead",
        Access::Require(Grant::OverlayWrite),
        |c: &Control, caller: &Caller, asked| c
            .overlays
            .read_ahead(caller, asked, &|repo| { c.may_read_source(caller, repo) })
    ),
    typed!(
        "network/fetch",
        Access::Owner(OWNER_NETWORK_MSG),
        |c: &Control, _: &Caller, asked| c.fetch.run(asked)
    ),
    typed!(
        "network/tunnel",
        Access::Owner(OWNER_NETWORK_MSG),
        |c: &Control, _: &Caller, asked| c.tunnel.run(asked)
    ),
    typed_no_params!(
        "network/client_certificates",
        Access::Require(Grant::ConfigWrite),
        |c: &Control, _: &Caller| Ok(c.client_certificates.list())
    ),
    raw(
        "worktree/new",
        Access::Require(Grant::Worktree),
        Control::r_worktree,
    ),
    raw(
        "worktree/status",
        Access::Require(Grant::Worktree),
        Control::r_worktree,
    ),
    raw(
        "worktree/remove",
        Access::Require(Grant::Worktree),
        Control::r_worktree,
    ),
    raw(
        "worktree/diff",
        Access::Require(Grant::Worktree),
        Control::r_worktree,
    ),
    raw(
        "worktree/commit",
        Access::Owner(OWNER_PUBLISH_MSG),
        Control::r_worktree,
    ),
    raw(
        "worktree/push",
        Access::Owner(OWNER_PUBLISH_MSG),
        Control::r_worktree,
    ),
    raw(
        "worktree/pull_request",
        Access::Owner(OWNER_PUBLISH_MSG),
        Control::r_worktree,
    ),
    rpc(
        "store/list",
        Access::Require(Grant::StoreRead),
        Control::r_stores_read,
    ),
    rpc(
        "store/overview",
        Access::Require(Grant::StoreRead),
        Control::r_stores_read,
    ),
    rpc(
        "store/extensions",
        Access::Require(Grant::StoreRead),
        Control::r_stores_read,
    ),
    rpc(
        "store/report",
        Access::Dynamic(&[Grant::StoreRead, Grant::StorePrograms]),
        Control::r_stores_report,
    ),
    rpc(
        "store/latest",
        Access::Require(Grant::StoreRead),
        Control::r_stores_read,
    ),
    rpc(
        "store/plan",
        Access::Require(Grant::StoreRead),
        Control::r_stores_read,
    ),
    rpc(
        "store/source_check",
        Access::Require(Grant::StoreRead),
        Control::r_stores_source,
    ),
    rpc(
        "store/models",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_programs,
    ),
    rpc(
        "store/model",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_programs,
    ),
    rpc(
        "store/model_setting",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_programs,
    ),
    rpc(
        "store/rollback",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_programs,
    ),
    rpc(
        "store/remove",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_programs,
    ),
    rpc(
        "store/queue",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_jobs,
    ),
    rpc(
        "store/jobs",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_jobs,
    ),
    rpc(
        "store/job_answer",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_jobs,
    ),
    rpc(
        "store/job_cancel",
        Access::Require(Grant::StorePrograms),
        Control::r_stores_jobs,
    ),
    typed!(
        "store/index",
        Access::Dynamic(&[
            Grant::OverlayRead,
            Grant::StorePrograms,
            Grant::OverlayWrite,
        ]),
        |c: &Control, caller: &Caller, asked| c.store_index_spaced(
            caller,
            &asked,
            std::time::Duration::ZERO
        )
    ),
    rpc(
        "telemetry/catalog",
        Access::Owner(OWNER_TELEMETRY_MSG),
        Control::r_telemetry,
    ),
    rpc(
        "telemetry/status",
        Access::Owner(OWNER_TELEMETRY_MSG),
        Control::r_telemetry,
    ),
    rpc(
        "telemetry/test",
        Access::Owner(OWNER_TELEMETRY_MSG),
        Control::r_telemetry,
    ),
    typed!(
        "history/export",
        Access::Owner(OWNER_HISTORY_MSG),
        |c: &Control, _: &Caller, asked| c.history_export(&asked)
    ),
    typed!(
        "history/move",
        Access::Owner(OWNER_HISTORY_MSG),
        |c: &Control, _: &Caller, asked| c.history_move(&asked)
    ),
    typed_no_params!(
        "history/portable",
        Access::Owner(OWNER_HISTORY_MSG),
        |c: &Control, _: &Caller| c.history_portable()
    ),
    typed_no_params!(
        "history/status",
        Access::Owner(OWNER_HISTORY_MSG),
        |c: &Control, _: &Caller| c.history_status()
    ),
    rpc(
        "history/account",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/importable",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/import",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/imported",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/stores",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/sessions",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/test",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/copy",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/delete",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    rpc(
        "history/sql",
        Access::Owner(OWNER_HISTORY_MSG),
        Control::r_history,
    ),
    typed_no_params!(
        "assistant/info",
        Access::Owner(OWNER_ASSISTANT_MSG),
        |c: &Control, _: &Caller| c.assistant_info()
    ),
    typed_no_params!(
        "assistant/open",
        Access::Owner(OWNER_ASSISTANT_MSG),
        |c: &Control, _: &Caller| c.assistant_open()
    ),
    rpc(
        "schedules/list",
        Access::Owner(OWNER_SCHEDULES_MSG),
        Control::r_schedules,
    ),
    rpc(
        "schedules/set",
        Access::Owner(OWNER_SCHEDULES_MSG),
        Control::r_schedules,
    ),
    rpc(
        "schedules/remove",
        Access::Owner(OWNER_SCHEDULES_MSG),
        Control::r_schedules,
    ),
    rpc(
        "schedules/run",
        Access::Owner(OWNER_SCHEDULES_MSG),
        Control::r_schedules,
    ),
    rpc(
        "accounts/providers",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/catalog",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/list",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/remove",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/keep",
        Access::Require(Grant::ConfigWrite),
        Control::r_accounts,
    ),
    rpc(
        "accounts/free",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/entries",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/offer",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "secret_shares/list",
        Access::Require(Grant::ConfigRead),
        Control::r_accounts,
    ),
    rpc(
        "secret_shares/set",
        Access::Require(Grant::ConfigWrite),
        Control::r_accounts,
    ),
    typed_no_params!(
        "environments/list",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| c.environments_list()
    ),
    typed_no_params!(
        "environments/offers",
        Access::Require(Grant::ConfigRead),
        |c: &Control, _: &Caller| c.environments_offers()
    ),
    typed!(
        "environments/set",
        Access::Require(Grant::ConfigWrite),
        |c: &Control, caller: &Caller, asked| c.environments_set(caller, asked)
    ),
    typed!(
        "environments/remove",
        Access::Require(Grant::ConfigWrite),
        |c: &Control, _: &Caller, asked| c.environments_remove(asked)
    ),
    typed_no_params!(
        "routes/list",
        Access::Require(Grant::ConfigRead),
        |c: &Control, caller: &Caller| c.routes_list(caller)
    ),
    typed!(
        "routes/unlock",
        Access::Require(Grant::ConfigRead),
        |c: &Control, caller: &Caller, asked| c.routes_unlock(caller, asked)
    ),
    typed!(
        "routes/lock",
        Access::Require(Grant::ConfigRead),
        |_: &Control, caller: &Caller, asked| super::route_unlock::lock(caller, asked)
    ),
    rpc(
        "routes/offers",
        Access::Require(Grant::ConfigRead),
        Control::r_accounts,
    ),
    typed!(
        "routes/test",
        Access::Require(Grant::ConfigRead),
        |c: &Control, caller: &Caller, asked| c.routes_test(caller, asked)
    ),
    rpc(
        "routes/set",
        Access::Require(Grant::ConfigWrite),
        Control::r_accounts,
    ),
    rpc(
        "routes/remove",
        Access::Require(Grant::ConfigWrite),
        Control::r_accounts,
    ),
    rpc(
        "routes/default",
        Access::Require(Grant::ConfigWrite),
        Control::r_accounts,
    ),
    rpc(
        "accounts/set_route",
        Access::Require(Grant::ConfigWrite),
        Control::r_accounts,
    ),
    rpc(
        "pools/list",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "pools/set",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "pools/remove",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "pools/turn",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    typed_no_params!(
        "roles/list",
        Access::Require(Grant::Accounts),
        |c: &Control, _: &Caller| c.roles_list(&crate::options::limits::Endpoints::default())
    ),
    typed!(
        "roles/resolve",
        Access::Require(Grant::Accounts),
        |c: &Control, _: &Caller, asked| c
            .roles_resolve(&asked, &crate::options::limits::Endpoints::default())
    ),
    typed!(
        "roles/served",
        Access::Require(Grant::Accounts),
        |c: &Control, _: &Caller, asked| c.roles_served(&asked)
    ),
    typed!(
        "roles/bind",
        Access::Require(Grant::Accounts),
        |c: &Control, _: &Caller, asked| c.roles_bind(&asked)
    ),
    typed!(
        "roles/unbind",
        Access::Require(Grant::Accounts),
        |c: &Control, _: &Caller, asked| c.roles_unbind(&asked)
    ),
    typed!(
        "roles/continue",
        Access::Require(Grant::Accounts),
        |c: &Control, _: &Caller, asked| c.roles_continue(&asked)
    ),
    typed!(
        "usage/summary",
        Access::Require(Grant::Usage),
        |c: &Control, _: &Caller, asked| c.usage_summary(&asked)
    ),
    rpc(
        "usage/limits",
        Access::Require(Grant::Usage),
        Control::r_usage_limits,
    ),
    typed!(
        "usage/read",
        Access::Require(Grant::Usage),
        |c: &Control, _: &Caller, asked| super::usage_read::call(
            c.accounts()?,
            c.usage.as_deref(),
            c.seats.as_deref(),
            &c.usage_cache,
            asked
        )
    ),
    typed_no_params!(
        "limits/state",
        Access::Require(Grant::Usage),
        |c: &Control, _: &Caller| c.limits_state()
    ),
    typed!(
        "limits/allow",
        Access::Owner(OWNER_LIMITS_MSG),
        |c: &Control, _: &Caller, asked| c.limits_allow(asked)
    ),
    typed!(
        "options/choices",
        Access::Open,
        |c: &Control, caller: &Caller, asked| super::choices::call(c.accounts()?, caller, asked)
    ),
    typed!(
        "kb/offers",
        Access::Require(Grant::Accounts),
        |c: &Control, caller: &Caller, asked| super::kb_offers::call_offers(
            c.accounts.as_ref(),
            c.assist.as_ref(),
            c.stores().ok().as_deref(),
            caller,
            &asked
        )
    ),
    typed!(
        "kb/test",
        Access::Require(Grant::Accounts),
        |c: &Control, caller: &Caller, asked| super::kb_offers::call_test(
            c.accounts.as_ref(),
            c.assist.as_ref(),
            c.stores().ok().as_deref(),
            caller,
            &asked
        )
    ),
    rpc(
        "assist/transcribe",
        Access::Require(Grant::Voice),
        Control::r_assist_voice,
    ),
    rpc(
        "assist/speak",
        Access::Require(Grant::Voice),
        Control::r_assist_voice,
    ),
    rpc(
        "assist/audio",
        Access::Require(Grant::Voice),
        Control::r_assist_voice,
    ),
    rpc(
        "assist/stop",
        Access::Require(Grant::Voice),
        Control::r_assist_voice,
    ),
    typed!(
        "discover/nearby",
        Access::Require(Grant::Discover),
        |_: &Control, _: &Caller, asked| Ok(super::discover::nearby(&asked))
    ),
    typed_no_params!(
        "speech/offers",
        Access::Require(Grant::Voice),
        |c: &Control, caller: &Caller| super::speech_offers::call_offers(
            caller,
            &c.files,
            &super::speech_offers::Lend::new(c.accounts.as_ref(), c.stores().ok().as_deref()),
        )
    ),
    typed!(
        "speech/enable",
        Access::Require(Grant::VoiceSetup),
        |c: &Control, caller: &Caller, asked| super::speech_offers::call_enable(
            caller,
            &c.files,
            &super::speech_offers::Lend::new(c.accounts.as_ref(), c.stores().ok().as_deref()),
            &asked
        )
    ),
    rpc(
        "speech/voices",
        Access::Require(Grant::Voice),
        Control::r_say,
    ),
    rpc("speech/say", Access::Require(Grant::Voice), Control::r_say),
    rpc(
        "speech/audio",
        Access::Require(Grant::Voice),
        Control::r_say,
    ),
    rpc("speech/stop", Access::Require(Grant::Voice), Control::r_say),
    rpc(
        "speech/say_configure",
        Access::Require(Grant::VoiceSetup),
        Control::r_say,
    ),
    rpc(
        "speech/providers",
        Access::Require(Grant::Voice),
        Control::r_speech,
    ),
    rpc(
        "speech/configure",
        Access::Require(Grant::VoiceSetup),
        Control::r_speech,
    ),
    rpc(
        "speech/open",
        Access::Require(Grant::Voice),
        Control::r_speech,
    ),
    rpc(
        "speech/push",
        Access::Require(Grant::Voice),
        Control::r_speech,
    ),
    rpc(
        "speech/finish",
        Access::Require(Grant::Voice),
        Control::r_speech,
    ),
    rpc(
        "speech/cancel",
        Access::Require(Grant::Voice),
        Control::r_speech,
    ),
    rpc(
        "shell/list",
        Access::Any(&[Grant::StoreRead, Grant::Terminal]),
        Control::r_shell_list,
    ),
    typed_no_params!(
        "terminal/open",
        Access::Require(Grant::Terminal),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    typed_no_params!(
        "terminal/write",
        Access::Require(Grant::Terminal),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    typed_no_params!(
        "terminal/resize",
        Access::Require(Grant::Terminal),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    typed_no_params!(
        "terminal/scrollback",
        Access::Require(Grant::Terminal),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    typed_no_params!(
        "terminal/close",
        Access::Require(Grant::Terminal),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    rpc(
        "portal/instances",
        Access::Require(Grant::Portal),
        Control::r_portal,
    ),
    rpc(
        "portal/stop",
        Access::Require(Grant::Portal),
        Control::r_portal,
    ),
    rpc(
        "portal/remove",
        Access::Require(Grant::Portal),
        Control::r_portal,
    ),
    rpc(
        "portal/settings",
        Access::Require(Grant::Portal),
        Control::r_portal,
    ),
    rpc(
        "portal/settings_set",
        Access::Require(Grant::Portal),
        Control::r_portal,
    ),
    rpc("setup/state", Access::Open, Control::r_setup),
    rpc(
        "setup/submit",
        Access::Require(Grant::ServicesSetup),
        Control::r_setup,
    ),
    rpc(
        "setup/skip",
        Access::Require(Grant::ServicesSetup),
        Control::r_setup,
    ),
    typed_no_params!(
        "asks/watch",
        Access::Any(&[Grant::Asks, Grant::ServicesSetup]),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    typed_no_params!(
        "notify/subscribe",
        Access::Require(Grant::Notify),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    typed_no_params!(
        "notify/attended",
        Access::Require(Grant::Notify),
        |_: &Control, _: &Caller| Control::needs_output_link()
    ),
    rpc(
        "notify/notifiers",
        Access::Require(Grant::Notify),
        Control::r_notify,
    ),
    rpc(
        "notify/events",
        Access::Require(Grant::Notify),
        Control::r_notify,
    ),
    rpc(
        "notify/test",
        Access::Require(Grant::Notify),
        Control::r_notify,
    ),
    rpc(
        "notify/keep",
        Access::Require(Grant::Notify),
        Control::r_notify,
    ),
    typed_no_params!(
        "store/apply",
        Access::Require(Grant::StorePrograms),
        |_: &Control, _: &Caller| Control::needs_progress_link()
    ),
    rpc(
        "accounts/add",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/login",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/sign_ins",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/sign_in_answer",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    rpc(
        "accounts/sign_in_cancel",
        Access::Require(Grant::Accounts),
        Control::r_accounts,
    ),
    typed_no_params!(
        "host/pair",
        Access::Require(Grant::Hosting),
        |_: &Control, _: &Caller| Control::needs_progress_link()
    ),
];

/// The name a request line calls, read without the rest of it.
#[derive(serde::Deserialize)]
struct Called<'a> {
    #[serde(borrow)]
    method: Option<&'a str>,
}

impl Control {
    /// Whether `method` is one a layer or a service of this host answers, which no route of the dispatcher does.
    fn in_carried_namespace(&self, method: &str) -> bool {
        !ROUTES.iter().any(|route| route.method == method)
            && (self
                .services
                .as_ref()
                .is_some_and(|services| services.has_namespace(method))
                || self
                    .layers
                    .as_ref()
                    .is_some_and(|layers| layers.has_namespace(method)))
    }

    /// The answer to one request line. A host logging at `debug` says, for each, its `method` and how long it took in `ms`.
    pub(crate) fn handle(&self, caller: &Caller, line: &[u8]) -> Option<Vec<u8>> {
        if !tracing::enabled!(tracing::Level::DEBUG) {
            return self.answer_line(caller, line);
        }
        let started = std::time::Instant::now();
        let answer = self.answer_line(caller, line);
        if let Some(method) = serde_json::from_slice::<Called<'_>>(line)
            .ok()
            .and_then(|called| called.method)
        {
            tracing::debug!(
                method = %method,
                ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "control: answered"
            );
        }
        answer
    }

    fn answer_line(&self, caller: &Caller, line: &[u8]) -> Option<Vec<u8>> {
        let request: Value = match serde_json::from_slice(line) {
            Ok(request) => request,
            Err(_) => return Some(error_line(&Value::Null, NOT_JSON, "that is not JSON")),
        };
        let id = request.get("id")?.clone();
        let mut params = request.get("params").cloned().unwrap_or(Value::Null);
        let language = request
            .get("method")
            .and_then(Value::as_str)
            .and_then(|method| {
                crate::words::take_language(method, &mut params).or_else(|| {
                    // A layer's or a service's method keeps `language` among its parameters: the library behind it may word its own
                    // refusals, and the host says the rest.
                    crate::words::asked_language(&params)
                        .filter(|_| self.in_carried_namespace(method))
                })
            });
        let outcome = match request.get("method").and_then(Value::as_str) {
            Some(method) => match ROUTES.iter().find(|route| route.method == method) {
                Some(route) => match route.access.check(caller) {
                    Err(error) => Err(error),
                    Ok(()) => match route.handler {
                        Handler::Rpc(run) => run(self, caller, method, &params),
                        Handler::Raw(run) => return Some(run(self, caller, method, &request, &id)),
                    },
                },
                None if method.starts_with("terminal/") => {
                    allow(caller, Grant::Terminal).and_then(|()| {
                        Err((
                            REFUSED,
                            "this needs a link that can carry its output".to_owned(),
                        ))
                    })
                }
                None if self
                    .services
                    .as_ref()
                    .is_some_and(|services| services.has_namespace(method)) =>
                {
                    self.allow_service(caller, method)
                        .and_then(|()| self.services_call(caller, method, &params))
                }
                None if self
                    .layers
                    .as_ref()
                    .is_some_and(|layers| layers.has_namespace(method)) =>
                {
                    self.layers_call(caller, method, &params)
                }
                None => Err((NO_METHOD, "this host has no such method".to_owned())),
            },
            None => Err((NO_METHOD, "this host has no such method".to_owned())),
        };
        if outcome.is_err()
            && request.get("method").and_then(Value::as_str) == Some("extension/apply")
        {
            self.update_failed();
        }
        Some(match outcome {
            Ok(mut result) => {
                if let Some(language) = &language {
                    crate::words::localize(
                        request
                            .get("method")
                            .and_then(Value::as_str)
                            .unwrap_or_default(),
                        &mut result,
                        language,
                    );
                }
                serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
                    .unwrap_or_default()
            }
            Err((code, message)) => match &language {
                Some(language) => error_line(
                    &id,
                    code,
                    &crate::words::localize_message(&message, language),
                ),
                None => error_line(&id, code, &message),
            },
        })
    }
}
