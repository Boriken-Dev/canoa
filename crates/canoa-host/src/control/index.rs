//! `store/index`: every catalog and program store this host lists, as one normalized list answered from the index's cache.

use serde_json::{Value, json};

use super::index_rows::{
    Entry, IndexParams, IndexReply, ProgramEntry, ProgramNeeds, ProgramsSourceRow, SourceRow,
};
use super::params::{read, reply};
use super::store_rows::{StoreList, StoreRow};
use super::typed_wire::Typed;
use super::{Caller, Control, DENIED, Grant};
use crate::store::index::catalog_rows;

type Outcome = Result<Value, (i32, String)>;

impl Control {
    /// `store/index` `{"refresh"?: bool, "icons"?: bool}` -> `{"schema", "sources": [...], "entries": [...]}`.
    ///
    /// Catalog entries are read with `overlay.read` and program entries with `store.programs`; a key holding one sees only
    /// that half, and one holding neither is refused. The sources are the ones canoa.cfg lists: a key names none, so the
    /// host fetches only places its owner chose. `refresh` forces the fetch, which is `overlay.write`'s.
    pub(super) fn store_index(&self, caller: &Caller, params: &Value) -> Outcome {
        self.store_index_spaced(caller, params, std::time::Duration::ZERO)
    }

    /// `store/index`, where a refresh is asked of a source only if its last attempt is at least `gap` old.
    pub(super) fn store_index_spaced(
        &self,
        caller: &Caller,
        params: &Value,
        gap: std::time::Duration,
    ) -> Outcome {
        let catalogs = caller.may(Grant::OverlayRead);
        let programs = caller.may(Grant::StorePrograms);
        if !catalogs && !programs {
            return Err((
                DENIED,
                "this key has neither the overlay.read nor the store.programs grant".to_owned(),
            ));
        }
        let asked: IndexParams = read("store/index", params)?;
        let refresh = asked.refresh == Some(true);
        let icons = asked.icons == Some(true);
        if refresh && catalogs && !caller.may(Grant::OverlayWrite) {
            return Err((
                DENIED,
                "refresh fetches sources, which takes the overlay.write grant".to_owned(),
            ));
        }
        let mut sources = Vec::new();
        let mut entries = Vec::new();
        if catalogs {
            let store = self.store_section();
            let rows = catalog_rows(crate::store::catalogs::table_of(&store, "overlays"));
            self.index.use_sources(self.content_sources());
            for (row, answer) in
                rows.iter().zip(
                    self.index
                        .catalogs_spaced(&self.overlays, &rows, refresh, gap),
                )
            {
                let mut shown = answer.source;
                let mut kept = answer.entries;
                if icons && let Ok(source) = row {
                    let commit = shown.commit().to_owned();
                    for entry in &mut kept {
                        let Some(icon) = entry.icon.as_mut() else {
                            continue;
                        };
                        if let Some(bytes) = self.index.icon_bytes(source, &commit, &icon.file) {
                            icon.data = Some(data_encoding::BASE64.encode(&bytes));
                        }
                    }
                }
                shown.counted(kept.len());
                sources.push(shown);
                entries.extend(
                    kept.into_iter()
                        .map(|entry| Entry::Catalog(Box::new(entry))),
                );
            }
        }
        if programs {
            let listed = self
                .stores()
                .and_then(|stores| stores.read("store/list", &json!({}), None))
                .and_then(|listed| {
                    serde_json::from_value::<StoreList>(listed)
                        .map_err(|error| (super::REFUSED, error.to_string()))
                });
            match listed {
                Ok(listed) => {
                    let count = listed.stores.len();
                    entries.extend(
                        listed
                            .stores
                            .iter()
                            .map(|info| Entry::Program(Box::new(program_entry(info)))),
                    );
                    sources.push(SourceRow::Programs(ProgramsSourceRow {
                        id: "programs",
                        kind: "programs",
                        stale: false,
                        refreshing: false,
                        problem: None,
                        entries: count,
                    }));
                }
                Err((_, why)) => sources.push(SourceRow::Programs(ProgramsSourceRow {
                    id: "programs",
                    kind: "programs",
                    stale: true,
                    refreshing: false,
                    problem: Some(why),
                    entries: 0,
                })),
            }
        }
        Ok(reply(&IndexReply {
            schema: 1,
            sources,
            entries,
        }))
    }
}

/// An agent program store as one entry: what the host knows of it with no network.
fn program_entry(row: &StoreRow) -> ProgramEntry {
    let info = &row.info.0;
    ProgramEntry {
        id: format!("programs:program:{}:{}", row.provider, info.program),
        kind: "program",
        catalog: "programs",
        name: info.title.clone(),
        summary: Some(format!("Published by {}", info.publisher)),
        source: row.provider.clone(),
        version: None,
        tags: Vec::new(),
        requirements: ProgramNeeds {
            platforms: info.platforms.iter().cloned().map(Typed).collect(),
            serves: info.serves.iter().cloned().map(Typed).collect(),
        },
        pin: None,
        contents: None,
        icon: None,
        homepage: info.homepage.clone(),
        program: info.program.clone(),
        provider: row.provider.clone(),
        channels: info.channels.clone(),
    }
}

/// How old a source's last attempt must be before a tool's `refresh` fetches it again.
const TOOL_REFRESH_GAP: std::time::Duration = std::time::Duration::from_secs(60);

/// What the `canoa-store` tools read of this host: the index as a key holding the grants they were given would read it, a program
/// store's plan that is kept for nobody, and what canoa.cfg names. Nothing else of the control channel is reachable through it.
pub(crate) struct ToolsBackend(pub(crate) std::sync::Arc<Control>);

impl crate::store::mcp::Backend for ToolsBackend {
    fn index(
        &self,
        grants: &std::collections::BTreeSet<Grant>,
        refresh: bool,
    ) -> Result<Value, String> {
        let caller = Caller::Peer {
            id: crate::store::mcp::SERVER_NAME.to_owned(),
            grants: grants.clone(),
            own: false,
        };
        // An agent that asks again and again must not make the host fetch again and again.
        self.0
            .store_index_spaced(&caller, &json!({"refresh": refresh}), TOOL_REFRESH_GAP)
            .map_err(|(_, why)| why)
    }

    fn plan(&self, provider: &str, action: &str, version: Option<&str>) -> Result<Value, String> {
        let mut params = json!({"provider": provider, "action": action});
        if let Some(version) = version {
            params["version"] = json!(version);
        }
        // No owner: the plan is returned and kept for no key, so no apply can name it.
        self.0
            .stores()
            .and_then(|stores| {
                stores.trust_from(&self.0.store_section());
                stores.read("store/plan", &params, None)
            })
            .map_err(|(_, why)| why)
    }

    fn prepare(
        &self,
        session: &str,
        grants: &std::collections::BTreeSet<Grant>,
        change: &crate::store::mcp::Change,
    ) -> Result<crate::store::mcp::Prepared, String> {
        self.0.tool_prepare(session, grants, change)
    }

    fn commit(
        &self,
        session: &str,
        grants: &std::collections::BTreeSet<Grant>,
        prepared: &crate::store::mcp::Prepared,
        cancel: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Value, String> {
        self.0.tool_commit(session, grants, prepared, cancel)
    }

    fn discard(&self, session: &str, prepared: &crate::store::mcp::Prepared) {
        // The grants only name the caller whose plan it was: dropping a plan needs none.
        self.0
            .tool_discard(session, &std::collections::BTreeSet::new(), prepared);
    }

    fn installed(&self) -> crate::store::mcp::Installed {
        let section = |name: &str| {
            self.0
                .files
                .config_get(&json!({"section": name}))
                .ok()
                .and_then(|answer| answer.get("value").cloned())
        };
        let mut installed = crate::store::mcp::Installed::default();
        if let Some(Value::Object(overlays)) = section("overlays") {
            installed.overlays.extend(overlays.keys().cloned());
        }
        if let Some(Value::Object(loadouts)) = section("loadouts") {
            for loadout in loadouts.values() {
                if let Some(Value::Array(skills)) = loadout.get("skills") {
                    installed
                        .skills
                        .extend(skills.iter().filter_map(Value::as_str).map(str::to_owned));
                }
            }
        }
        installed
    }
}
