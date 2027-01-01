//! `history/export` and `history/move`: a recorded session read back in the standard format, or carried to another source.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths are std's"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use canoa::history_store::rows::Attachments;
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::{CacheLifetime, SessionExport, SessionImport};
use coqui_acp_history::paging::{PageError, page};
use serde_json::{Value, json};

use super::account_move::export_from;
use super::{BAD_PARAMS, Control, NOT_FOUND, REFUSED, bad, text_param};
use crate::history::{self, Store, StoreError};
use crate::kind;
use crate::serve::LiveHarness;

/// The most a page of an export holds, in bytes of history text.
pub(crate) const MAX_PAGE_BYTES: u64 = 4 * 1024 * 1024;
const DEFAULT_PAGE_BYTES: u64 = 1024 * 1024;

/// The recorded histories and the sources a session can move to.
pub(crate) struct Moves {
    pub(crate) store: Arc<Store>,
    pub(crate) targets: BTreeMap<String, Arc<LiveHarness>>,
    /// Where the harnesses keep the sessions the person may bring in.
    pub(crate) homes: super::import::Homes,
}

impl core::fmt::Debug for Moves {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Moves")
            .field("targets", &self.targets.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

fn from_store(error: &StoreError) -> (i32, String) {
    match error {
        StoreError::Missing => (NOT_FOUND, error.to_string()),
        _ => (REFUSED, error.to_string()),
    }
}

pub(super) fn new_uuid() -> Result<String, (i32, String)> {
    crate::accounts::commands::uuid_v4().map_err(|why| (REFUSED, why))
}

impl Control {
    pub(super) fn history_call(
        &self,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let moves = self
            .history
            .as_ref()
            .ok_or((REFUSED, StoreError::Off.to_string()))?;
        let entry = text_param(params, "entry")?.ok_or_else(|| bad("entry is needed"))?;
        let session = text_param(params, "session")?.ok_or_else(|| bad("session is needed"))?;
        if entry.len() > 256 || session.len() > 256 {
            return Err(bad("entry and session are at most 256 bytes"));
        }
        if method == "history/move" {
            return moves.moved_from(entry, session, params);
        }
        if !moves.store.recording() {
            return Err((REFUSED, StoreError::Off.to_string()));
        }
        let attachments = match text_param(params, "attachments")? {
            None => Attachments::Embed,
            Some(name) => {
                Attachments::named(name).ok_or_else(|| bad("attachments is embed or digest"))?
            }
        };
        let doc = moves
            .store
            .load_with(entry, session, attachments)
            .map_err(|e| from_store(&e))?;
        // A history's lines do not say which prompts were the host's own, so the answer does, for what shows them.
        export(&doc, params, |page| {
            self.services.as_ref().map_or_else(Vec::new, |services| {
                crate::host_turns::among(services.db(), entry, session, page)
            })
        })
    }

    /// `history/portable`: what each source that runs a harness can export and import.
    pub(super) fn history_portable(&self) -> Result<Value, (i32, String)> {
        let moves = self
            .history
            .as_ref()
            .ok_or((REFUSED, StoreError::Off.to_string()))?;
        Ok(json!({"entries": moves.portable()}))
    }

    /// `history/status`: whether sessions are being recorded, whether the store may be changed, and what the person should be told
    /// of it (a store a newer version made is read and not written; one that could not be opened records nothing).
    pub(super) fn history_status(&self) -> Result<Value, (i32, String)> {
        let moves = self
            .history
            .as_ref()
            .ok_or((REFUSED, StoreError::Off.to_string()))?;
        let store = &moves.store;
        Ok(json!({
            "recording": store.recording(),
            "writable": store.writable(),
            "notice": store.notice(),
        }))
    }
}

fn export(
    doc: &coqui_acp_history::Document,
    params: &Value,
    turns: impl FnOnce(&str) -> Vec<crate::host_turns::Told>,
) -> Result<Value, (i32, String)> {
    let max = match params.get("max_bytes") {
        None | Some(Value::Null) => DEFAULT_PAGE_BYTES,
        Some(value) => value
            .as_u64()
            .filter(|max| (1..=MAX_PAGE_BYTES).contains(max))
            .ok_or_else(|| bad(&format!("max_bytes is 1 to {MAX_PAGE_BYTES}")))?,
    };
    let after = text_param(params, "after")?;
    let text = doc
        .to_string()
        .map_err(|e| (REFUSED, format!("the history cannot be written: {e}")))?;
    match page(&text, after, max) {
        Ok(page) => {
            let turns = turns(&page.text);
            let mut out = json!({"id": doc.header.id, "text": page.text});
            if !turns.is_empty()
                && let Ok(turns) = serde_json::to_value(turns)
            {
                out["turns"] = turns;
            }
            if let Some(next) = page.next {
                out["next"] = Value::String(next);
            }
            Ok(out)
        }
        Err(PageError::LineTooLarge(size)) => Err((
            REFUSED,
            format!("line too large: {size} bytes, more than max_bytes {max}"),
        )),
        Err(other) => Err(bad(&other.to_string())),
    }
}

/// The probes' working directory: a place no session of the agent's is in, so asking it finds none.
fn probe_cwd() -> String {
    std::env::temp_dir().to_string_lossy().into_owned()
}

/// What `harness` can export and import, found by asking its provider about a session that cannot exist: a refusal for want of
/// support says no, anything else (a session it does not have, an id it does not take) says it can.
fn portability(harness: &kind::Harness) -> Value {
    let cwd = probe_cwd();
    let Ok(id) = new_uuid() else {
        return json!({"export": false, "import": false, "replay": false, "why": "no randomness to probe with"});
    };
    let unsupported = |status: Status| status == Status::GUATIAO_ERR_UNSUPPORTED;
    let connection = harness.connection(None, None, CacheLifetime::default());
    let why = match connection
        .harness
        .export_session(SessionExport::new(id, cwd.clone()), connection.spawner)
    {
        Err(error) if unsupported(error.status) => error.message().to_owned(),
        _ => return json!({"export": true, "import": true, "replay": false}),
    };
    // Only an id that is no UUID and a history with nothing in it: a provider that seeds sessions refuses it as a bad value.
    let connection = harness.connection(None, None, CacheLifetime::default());
    match connection.harness.import_session(
        SessionImport::new("not-a-session-id", cwd, ""),
        connection.spawner,
    ) {
        Err(error) if unsupported(error.status) => {
            json!({"export": false, "import": false, "replay": false, "why": error.message()})
        }
        _ => json!({"export": false, "import": true, "replay": true, "why": why}),
    }
}

impl Moves {
    /// What each source that runs a harness can export and import, by the name of its entry.
    pub(super) fn portable(&self) -> Value {
        Value::Object(
            self.targets
                .iter()
                .map(|(name, harness)| (name.clone(), portability(&harness.current())))
                .collect(),
        )
    }

    /// The whole history of `session` of the entry `entry`: as the entry's own agent exports it from the folder of `account`
    /// (the entry's login when `None`), in `cwd`, else as this host recorded it. The program's file knows what it compacted
    /// and which words were a helper's; the record does not.
    ///
    /// # Errors
    ///
    /// Neither the agent nor the record has the session.
    pub(crate) fn exported_or_recorded(
        &self,
        entry: &str,
        account: Option<&str>,
        session: &str,
        cwd: &str,
    ) -> Result<coqui_acp_history::Document, String> {
        let why = match self.program_history(entry, account, session, cwd) {
            Ok(doc) => return Ok(doc),
            Err(why) => why,
        };
        if !self.store.recording() {
            return Err(why);
        }
        match self.store.load(entry, session) {
            Ok(doc) => Ok(doc),
            Err(StoreError::Missing) => Err(format!("{why}; the host has no record of it")),
            Err(other) => Err(format!("{why}; {other}")),
        }
    }

    fn program_history(
        &self,
        entry: &str,
        account: Option<&str>,
        session: &str,
        cwd: &str,
    ) -> Result<coqui_acp_history::Document, String> {
        let harness = self
            .targets
            .get(entry)
            .ok_or_else(|| format!("{entry} runs no harness whose sessions can be exported"))?
            .now();
        let text = super::account_move::export_beside(&harness, account, session, cwd).map_err(
            |failed| match failed {
                Ok((_, why)) => format!("{entry} cannot export it: {why}"),
                Err((_, why)) => why,
            },
        )?;
        let doc: coqui_acp_history::Document =
            text.parse()
                .map_err(|error: coqui_acp_history::HistoryError| {
                    format!("the exported history cannot be read: {error}")
                })?;
        let asked = doc
            .lines
            .iter()
            .any(|line| matches!(line.body, coqui_acp_history::Body::Prompt { .. }));
        if !asked {
            return Err(format!("{entry} exported a session with no turn in it"));
        }
        Ok(doc)
    }

    /// Imports `doc` into the entry `entry` at a new session id, on the account `account` when it has one, and keeps it as that
    /// session's history. Answers the id and what the import could not carry.
    ///
    /// # Errors
    ///
    /// The entry is not one that runs a harness, or it did not take the history.
    pub(crate) fn take(
        &self,
        entry: &str,
        account: Option<&str>,
        doc: &coqui_acp_history::Document,
        cwd: &str,
    ) -> Result<(String, coqui_acp_api::ImportReport), String> {
        let target = self
            .targets
            .get(entry)
            .ok_or_else(|| format!("{entry} runs no harness that takes a history"))?
            .now();
        let target = &target;
        let session = new_uuid().map_err(|(_, why)| why)?;
        let moved = history::reidentified(doc, &session);
        let text = moved
            .to_string()
            .map_err(|e| format!("the history cannot be written: {e}"))?;
        let held = account
            .map(|name| super::account_move::hold(target, name))
            .transpose()
            .map_err(|(_, why)| why)?;
        let connection = target.connection(None, held.as_ref(), CacheLifetime::default());
        let mut ask =
            SessionImport::new(session.clone(), cwd, text).environment(target.login_environment());
        if let Some(held) = &held {
            ask = ask.account(held.grant());
        }
        let report = connection
            .harness
            .import_session(ask, connection.spawner)
            .map_err(|error| format!("{entry} did not take the history: {}", error.message()))?;
        drop(held);
        if self.store.recording()
            && let Err(error) = self.store.seed(entry, &session, &moved)
        {
            tracing::warn!("a moved session's history was not kept: {error}");
        }
        Ok((session, report))
    }

    /// `history/move`: the session as its own agent exports it from where it ran, else as this host recorded it, carried to the
    /// source `to`. An export with fewer prompts than the record is passed over, so no turn is lost. A move from before a turn
    /// reads the record first: the caller counted the turns by it.
    pub(super) fn moved_from(
        &self,
        entry: &str,
        session: &str,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let recorded = if self.store.recording() {
            match self.store.load(entry, session) {
                Ok(doc) => Some(doc),
                Err(StoreError::Missing) => None,
                Err(other) => return Err(from_store(&other)),
            }
        } else {
            None
        };
        let Some(recorded) = recorded else {
            let doc = self.exported(entry, session, params)?;
            return self.moved(&doc, params, "provider");
        };
        let whole = params.get("before").is_none_or(Value::is_null);
        let cwd = text_param(params, "cwd")?
            .map(str::to_owned)
            .or_else(|| recorded.header.cwd.clone());
        if whole && let Some(cwd) = cwd {
            match self.program_history(entry, None, session, &cwd) {
                Ok(doc) if history::prompts(&doc) < history::prompts(&recorded) => {
                    tracing::debug!(
                        "a conversation is moved from the host's record: its own agent's history has fewer prompts"
                    )
                }
                Ok(mut doc) => {
                    doc.header.cwd.get_or_insert(cwd);
                    return self.moved(&doc, params, "provider");
                }
                Err(why) => {
                    tracing::debug!("a conversation is moved from the host's record: {why}")
                }
            }
        }
        self.moved(&recorded, params, "record")
    }

    /// The history of `session` as the agent behind `entry` exports it.
    fn exported(
        &self,
        entry: &str,
        session: &str,
        params: &Value,
    ) -> Result<coqui_acp_history::Document, (i32, String)> {
        let gone = || (NOT_FOUND, StoreError::Missing.to_string());
        let harness = &self.targets.get(entry).ok_or_else(gone)?.now();
        let cwd = text_param(params, "cwd")?.ok_or_else(|| {
            bad("cwd is needed: the host has no record of this session, so its agent is asked for it where it ran")
        })?;
        if cwd.chars().any(char::is_control) {
            return Err(bad("cwd is an absolute path"));
        }
        let text = match export_from(harness, None, session, cwd) {
            Ok(text) => text,
            Err(Err(refused)) => return Err(refused),
            Err(Ok((status, _))) if status == Status::GUATIAO_ERR_NOT_FOUND => return Err(gone()),
            Err(Ok((_, why))) => {
                return Err((
                    REFUSED,
                    format!(
                        "{entry} cannot export this conversation, and the host has no record of it: {why}"
                    ),
                ));
            }
        };
        text.parse()
            .map_err(|error: coqui_acp_history::HistoryError| {
                (
                    REFUSED,
                    format!("the exported history cannot be read: {error}"),
                )
            })
    }

    fn moved(
        &self,
        doc: &coqui_acp_history::Document,
        params: &Value,
        via: &str,
    ) -> Result<Value, (i32, String)> {
        let to = text_param(params, "to")?.ok_or_else(|| bad("to is needed"))?;
        let target = self.targets.get(to).ok_or_else(|| {
            (
                NOT_FOUND,
                "this host has no such source to move to".to_owned(),
            )
        })?;
        let target = &target.now();
        let cwd = text_param(params, "cwd")?
            .map(str::to_owned)
            .or_else(|| doc.header.cwd.clone())
            .ok_or_else(|| bad("cwd is needed: the history does not say where it ran"))?;
        let path = crate::share::plain(Path::new(&cwd));
        if !path.is_absolute() || cwd.chars().any(char::is_control) {
            return Err(bad("cwd is an absolute path"));
        }
        if !target.roots().is_empty()
            && !target
                .roots()
                .iter()
                .any(|root| path.starts_with(crate::share::plain(Path::new(root))))
        {
            return Err(bad("that source serves only under its working roots"));
        }
        let session = new_uuid()?;
        let cut;
        let doc = match params.get("before") {
            None | Some(Value::Null) => doc,
            Some(before) => {
                let turn = before
                    .as_u64()
                    .and_then(|turn| usize::try_from(turn).ok())
                    .ok_or_else(|| bad("before is a turn number, from 0"))?;
                cut = history::before_turn(doc, turn, text_param(params, "expect")?)
                    .map_err(|error| (BAD_PARAMS, error.to_string()))?;
                &cut
            }
        };
        let moved = history::reidentified(doc, &session);
        let text = moved
            .to_string()
            .map_err(|e| (REFUSED, format!("the history cannot be written: {e}")))?;
        let connection = target.connection(None, None, CacheLifetime::default());
        let report = connection
            .harness
            .import_session(
                SessionImport::new(session.clone(), cwd.clone(), text)
                    .environment(target.login_environment()),
                connection.spawner,
            )
            .map_err(|error| {
                let code = if error.status == Status::GUATIAO_ERR_BAD_VALUE {
                    BAD_PARAMS
                } else {
                    REFUSED
                };
                (
                    code,
                    format!("{to} did not take the history: {}", error.message()),
                )
            })?;
        // The session answers to its own history from here on, so it can be moved or exported again.
        let recorded = self.store.seed(to, &session, &moved);
        if let Err(error) = &recorded {
            tracing::warn!("a moved session's history was not kept: {error}");
        }
        let losses: Vec<Value> = report
            .losses
            .iter()
            .map(|loss| json!({"kind": loss.kind, "count": loss.count, "detail": loss.detail}))
            .collect();
        Ok(json!({
            "session": session,
            "entry": to,
            "cwd": cwd,
            "replayed": report.replayed(),
            "compacted": report.compacted,
            "seededFrom": report.seeded_from.as_ref().map(|point| point.line),
            "recorded": recorded.is_ok(),
            "via": via,
            "losses": losses,
        }))
    }
}
