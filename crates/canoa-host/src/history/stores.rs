//! The places sessions are kept, as the person sees them: the stores `[host.history]` names and the providers that could be one, a
//! test of a draft, a copy of sessions from one place to another, and the removal of sessions.
//!
//! A copy moves rows, never a rewritten history: every table's rows of the session are read from the source and written to the target
//! in one atomic write, so a turn's recorded properties and an attachment's bytes go with it.

use std::collections::BTreeMap;
use std::time::Instant;

use canoa::history_store::rows::{Source, read_document, to_rows};
use canoa::history_store::schema::{self, Fit};
use canoa::history_store::{
    Access, Cell, Change, Cond, HistoryDb, Op, Order, Rows, Select, StoreInfo, Write, all_of,
};
use canoa::history_store::{CAP_BLOBS, CAP_SQL, Sql};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_history::conversation::derived_uuid;
use coqui_acp_history::{Document, Header, Line, Origin, Stop, StopReason};
use serde_json::{Value, json};

use super::stores_rows::{
    Copied, CopyAnswer, Deleted, Limits, Offered, Place as PlaceRow, SessionRow, SessionsPage,
    SqlAnswer, Stores, Tried,
};
use super::{Db, Store, choose, held_in};

type Row = BTreeMap<String, Cell>;

/// A place sessions are kept, as a request names it: a store of the configuration (or a provider's id with its own settings), or a
/// draft that is not saved anywhere: a provider and its settings.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Place<'a> {
    /// An entry of `[host.history.stores]`, the primary, or a provider's id.
    Named(&'a str),
    /// A provider and its settings (a JSON object).
    Draft {
        provider: &'a str,
        settings: &'a str,
    },
}

impl Place<'_> {
    /// What the place is called in an answer.
    pub(crate) const fn label(&self) -> &str {
        match self {
            Self::Named(name) => name,
            Self::Draft { provider, .. } => provider,
        }
    }
}

/// What a copy does with a session the target already holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Conflict {
    /// Leaves it as it is and says so.
    Skip,
    /// Replaces it with the source's.
    Replace,
    /// Stops the copy at the first one.
    Fail,
}

impl Conflict {
    /// The word the control method takes.
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name {
            "skip" => Some(Self::Skip),
            "replace" => Some(Self::Replace),
            "fail" => Some(Self::Fail),
            _ => None,
        }
    }
}

/// What a copy does with the bytes of attachments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bytes {
    /// Copies them where the target keeps bytes; where it does not, the target knows the attachments by digest and the answer says
    /// how many (`attachment_by_digest`).
    Embed,
    /// Copies the attachments by digest only.
    Digest,
    /// Copies no attachment: the lines keep their references.
    Skip,
}

impl Bytes {
    /// The word the control method takes.
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name {
            "embed" => Some(Self::Embed),
            "digest" => Some(Self::Digest),
            "skip" => Some(Self::Skip),
            _ => None,
        }
    }
}

/// Where a copy writes.
struct Target<'a> {
    /// The store; none for a dry run into a place that does not exist yet.
    db: Option<&'a Db>,
    /// It is the primary store, so the host's limits apply.
    primary: bool,
    /// It keeps the bytes of attachments.
    keeps_bytes: bool,
}

/// What `history/copy` was asked.
pub(crate) struct Copy<'a> {
    pub(crate) from: Place<'a>,
    pub(crate) to: Place<'a>,
    /// The `sessions.id` of each session to copy; none: every session of `from`.
    pub(crate) ids: Option<Vec<String>>,
    pub(crate) on_conflict: Conflict,
    pub(crate) attachments: Bytes,
    pub(crate) dry_run: bool,
}

fn why(error: ProviderError) -> String {
    error.message.to_string()
}

/// A typed answer as the JSON the control channel carries.
fn shown<T: serde::Serialize>(answer: &T) -> Value {
    serde_json::to_value(answer).unwrap_or(Value::Null)
}

fn access(info: &StoreInfo) -> &'static str {
    match info.access {
        Access::ReadWrite => "read_write",
        Access::ReadOnly => "read_only",
    }
}

fn int(row: &Row, column: &str) -> i64 {
    row.get(column).and_then(Cell::as_int).unwrap_or(0)
}

fn text<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row.get(column).and_then(Cell::as_text)
}

fn text_of(row: &Row, column: &str) -> Option<String> {
    text(row, column).map(str::to_owned)
}

/// A title or folder as shown: control and bidirectional characters removed, cut at 120 characters.
fn clean(text: String) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(*c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(120)
        .collect()
}

fn maps(rows: &Rows) -> Vec<Row> {
    rows.rows
        .iter()
        .map(|cells| {
            rows.columns
                .iter()
                .cloned()
                .zip(cells.iter().cloned())
                .collect()
        })
        .collect()
}

/// Every row of `table` the filter picks, in the order, paged.
fn read_all(
    db: &dyn HistoryDb,
    table: &str,
    filter: Vec<Cond>,
    order: Vec<Order>,
) -> Result<Vec<Row>, String> {
    let mut select = Select::new(table, 500)
        .filtered(all_of(filter))
        .ordered(order);
    let mut out = Vec::new();
    loop {
        let rows = db.select(select.clone()).map_err(why)?;
        out.extend(maps(&rows));
        match rows.next {
            Some(next) => select.after = Some(next),
            None => return Ok(out),
        }
    }
}

fn sessions_of(db: &dyn HistoryDb, filter: Vec<Cond>) -> Result<Vec<Row>, String> {
    read_all(
        db,
        schema::SESSIONS,
        filter,
        vec![Order::desc("updated_at"), Order::asc("id")],
    )
}

/// The writes that remove a session and what hangs off it (not the attachments no other session names; see `orphans`).
fn removal(id: &str) -> Vec<Change> {
    [
        (schema::EVENT_ATTACHMENTS, "session_id"),
        (schema::EVENTS, "session_id"),
        (schema::TURNS, "session_id"),
        (schema::SESSIONS, "id"),
    ]
    .into_iter()
    .map(|(table, column)| Change::Delete {
        table: table.to_owned(),
        filter: all_of(vec![Cond::eq(column, Cell::text(id))]),
    })
    .collect()
}

/// The attachments of `shas` no event of any session names any more, as the writes that remove them.
fn orphans(db: &dyn HistoryDb, shas: &[String]) -> Vec<Change> {
    shas.iter()
        .filter(|sha| {
            db.count(
                Select::new(schema::EVENT_ATTACHMENTS, 1)
                    .filtered(all_of(vec![Cond::eq("sha256", Cell::text(sha.as_str()))])),
            )
            .is_ok_and(|n| n == 0)
        })
        .map(|sha| Change::Delete {
            table: schema::ATTACHMENTS.to_owned(),
            filter: all_of(vec![Cond::eq("sha256", Cell::text(sha.as_str()))]),
        })
        .collect()
}

/// The digests of the attachments the session `id` names.
fn attachments_of(db: &dyn HistoryDb, id: &str) -> Vec<String> {
    read_all(
        db,
        schema::EVENT_ATTACHMENTS,
        vec![Cond::eq("session_id", Cell::text(id))],
        Vec::new(),
    )
    .unwrap_or_default()
    .iter()
    .filter_map(|row| text(row, "sha256").map(str::to_owned))
    .collect()
}

/// A session of `db` by its id, or by the entry and session id its client used.
fn find_session(db: &dyn HistoryDb, id: &str) -> Result<Option<Row>, String> {
    Ok(sessions_of(db, vec![Cond::eq("id", Cell::text(id))])?
        .into_iter()
        .next())
}

impl Store {
    /// The store `name` names, opened: the primary as it is, an entry of `[host.history.stores]` or a provider's id with its own
    /// settings otherwise; with its description and whether it is the primary.
    fn open_place(&self, place: Place<'_>, create: bool) -> Result<(Db, StoreInfo, bool), String> {
        let home = self
            .home
            .as_deref()
            .ok_or_else(|| "the host has no state folder to keep sessions in".to_owned())?;
        let name = match place {
            Place::Named(name) => name,
            Place::Draft { provider, settings } => {
                let (db, info) =
                    choose::open_named(&self.registries.now(), provider, settings, home, create)?;
                return Ok((db, info, false));
            }
        };
        let (provider, settings) = self.place(name)?;
        if name == self.name
            && let Some(db) = &self.db
        {
            let info = choose::offered(&self.registries.now())
                .into_iter()
                .map(|(_, _, info)| info)
                .find(|info| info.id == provider)
                .ok_or_else(|| format!("the history store {provider} is not offered"))?;
            return Ok((db.clone(), info, true));
        }
        let (db, info) =
            choose::open_named(&self.registries.now(), &provider, &settings, home, create)?;
        Ok((db, info, false))
    }

    /// The name the primary store goes by.
    pub(crate) fn primary_name(&self) -> &str {
        &self.name
    }

    /// The provider id and the settings (a JSON object) the store `name` has.
    pub(crate) fn place_of(&self, name: &str) -> Result<(String, String), String> {
        self.place(name)
    }

    fn place(&self, name: &str) -> Result<(String, String), String> {
        match self.config.stores.get(name) {
            Some(entry) if !entry.enabled => Err(format!(
                "the history store {name} is switched off (enabled = false)"
            )),
            Some(entry) => Ok((
                entry.provider.clone().unwrap_or_else(|| name.to_owned()),
                // The provider kind takes its settings as JSON text (`canoa::history_store::OpenRequest`).
                entry
                    .settings_json()
                    .map_err(|why| format!("the history store {name}: {why}"))?,
            )),
            None => Ok((name.to_owned(), "{}".to_owned())),
        }
    }

    /// The writable store `name`, with its schema made when it has none, for a copy or a test to write into.
    fn writing_to(&self, place: Place<'_>) -> Result<(Db, bool, StoreInfo), String> {
        let name = place.label();
        let (db, info, primary) = self.open_place(place, true)?;
        if info.access == Access::ReadOnly {
            return Err(format!("{name} is read-only"));
        }
        // A store of tables of its own (a folder of .jsonl files) has no place for a session.
        if info.foreign
            && !db
                .schema()
                .is_ok_and(|state| state.tables.iter().any(|t| t.name == schema::SESSIONS))
        {
            let _ = db.release();
            return Err(format!(
                "{name} holds tables of its own and keeps no sessions"
            ));
        }
        if primary && !self.writable() {
            return Err(self
                .notice
                .clone()
                .unwrap_or_else(|| format!("{name} is read-only")));
        }
        if !primary && !info.foreign {
            let version = db.schema().map_err(why)?.version;
            match schema::fit(version) {
                Fit::Empty => db.migrate(schema::v1()).map_err(why)?,
                Fit::Current | Fit::Older(_) => {}
                Fit::Newer(stored) => {
                    return Err(format!(
                        "{name} was made by a newer version (schema {stored}) and is not written"
                    ));
                }
            }
        }
        Ok((db, primary, info))
    }

    /// The `history/stores` answer: every place sessions are kept (the primary first), and every provider that could be one.
    pub(crate) fn stores_answer(&self) -> Value {
        let offered: Vec<StoreInfo> = choose::offered(&self.registries.now())
            .into_iter()
            .map(|(_, _, info)| info)
            .collect();
        let mut names = vec![self.name.clone()];
        names.extend(
            self.config
                .stores
                .keys()
                .filter(|name| **name != self.name)
                .cloned(),
        );
        // A provider of another program's files or folders is a place of its own with no entry: named by its id, switched off by an
        // entry that says `enabled = false`.
        let used: Vec<String> = names
            .iter()
            .map(|name| {
                self.config
                    .stores
                    .get(name)
                    .and_then(|entry| entry.provider.clone())
                    .unwrap_or_else(|| name.clone())
            })
            .collect();
        for info in &offered {
            if info.foreign && !names.contains(&info.id) && !used.contains(&info.id) {
                names.push(info.id.clone());
            }
        }
        let stores: Vec<PlaceRow> = names
            .iter()
            .filter(|name| !name.is_empty())
            .map(|name| self.describe_place(name, &offered))
            .collect();
        let providers: Vec<Offered> = offered
            .iter()
            .map(|info| Offered {
                id: info.id.clone(),
                title: info.title.clone(),
                summary: info.summary.clone(),
                location: info.location.clone(),
                access: access(info).to_owned(),
                foreign: info.foreign,
                default: info.default,
                capabilities: info.capabilities.clone(),
                dialect: info.dialect.clone(),
                schema: crate::forms::Doc::maybe(info.schema.as_ref()),
                form: crate::forms::Form::maybe(info.form.as_ref()),
            })
            .collect();
        shown(&Stores {
            recording: self.recording(),
            writable: self.writable(),
            notice: self.notice().map(str::to_owned),
            primary: self.name.clone(),
            settings: Limits {
                record: self.config.record,
                max_session_bytes: self.config.max_session_bytes,
                max_sessions: self.config.max_sessions,
                max_total_bytes: self.config.max_total_bytes,
                attachment_bytes: self.config.attachment_bytes,
            },
            stores,
            providers,
        })
    }

    fn describe_place(&self, name: &str, offered: &[StoreInfo]) -> PlaceRow {
        let primary = name == self.name;
        let entry = self.config.stores.get(name);
        let provider = entry
            .and_then(|entry| entry.provider.clone())
            .unwrap_or_else(|| name.to_owned());
        let mut out = PlaceRow {
            name: name.to_owned(),
            primary,
            provider: provider.clone(),
            enabled: entry.is_none_or(|entry| entry.enabled),
            configured: entry.is_some(),
            ..PlaceRow::default()
        };
        if let Some(info) = offered.iter().find(|info| info.id == provider) {
            out.title = Some(info.title.clone());
            out.summary = Some(info.summary.clone());
            out.location = Some(info.location.clone());
            out.access = Some(access(info).to_owned());
            out.foreign = Some(info.foreign);
            out.capabilities = Some(info.capabilities.clone());
        }
        match self.open_place(Place::Named(name), false) {
            Err(problem) => {
                out.status = "unavailable".to_owned();
                out.why = Some(problem);
            }
            Ok((db, _, _)) => {
                out.status = "open".to_owned();
                if let Ok(stats) = db.stats() {
                    out.bytes = Some(stats.bytes);
                    out.sessions = Some(stats.rows.get(schema::SESSIONS).copied());
                    out.rows = Some(stats.rows);
                }
                if !primary {
                    let _ = db.release();
                }
            }
        }
        if primary {
            out.writable = Some(self.writable());
            out.notice = self.notice().map(str::to_owned);
        }
        out
    }

    /// `history/test`: opens the store a draft names, writes a sample session into it, reads it back and takes it out again, and says
    /// how long that took. A store with no schema gets it (the person is choosing this place); no setting is saved.
    pub(crate) fn test_answer(&self, provider: &str, settings: &str) -> Value {
        let started = Instant::now();
        let failed = |problem: String| {
            shown(&Tried::Failed {
                ok: false,
                why: problem,
            })
        };
        let Some(home) = self.home.as_deref() else {
            return failed("the host has no state folder to keep sessions in".to_owned());
        };
        let (db, info) =
            match choose::open_named(&self.registries.now(), provider, settings, home, true) {
                Ok(opened) => opened,
                Err(problem) => return failed(problem),
            };
        let outcome = (|| -> Result<(bool, usize), String> {
            let version = db.schema().map_err(why)?.version;
            let mut created = false;
            match schema::fit(version) {
                Fit::Empty => {
                    if info.foreign {
                        return Err("it holds no sessions' tables and takes none".to_owned());
                    }
                    db.migrate(schema::v1()).map_err(why)?;
                    created = true;
                }
                Fit::Current | Fit::Older(_) => {}
                Fit::Newer(stored) => {
                    return Err(format!(
                        "it was made by a newer version (schema {stored}); it is read, never written"
                    ));
                }
            }
            if info.access == Access::ReadOnly {
                return Ok((created, 0));
            }
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos());
            let id = derived_uuid(&format!("test\0{nanos}"), "canoa-host", 0);
            let sample = sample(&id);
            let source = Source {
                entry: "canoa_test".to_owned(),
                agent_session: id.clone(),
                origin: "recorded".to_owned(),
                imported_from: None,
                now_ms: crate::usage_splice::unix_now().saturating_mul(1000),
            };
            let rows = to_rows(&sample, &source).map_err(|e| e.to_string())?;
            db.write(Write {
                ops: rows.inserts(),
            })
            .map_err(why)?;
            let back = read_document(&*db, &id).map_err(|e| e.to_string());
            // The sample goes whatever the read said.
            let removed = db.write(Write { ops: removal(&id) }).map_err(why);
            let back = back?.ok_or("what was written could not be read back")?;
            removed?;
            if back.lines.len() != sample.lines.len() {
                return Err("what was read back is not what was written".to_owned());
            }
            let held = db
                .stats()
                .ok()
                .and_then(|stats| stats.rows.get(schema::SESSIONS).copied())
                .unwrap_or(0);
            Ok((created, usize::try_from(held).unwrap_or(0)))
        })();
        let _ = db.release();
        match outcome {
            Ok((created, sessions)) => shown(&Tried::Worked {
                ok: true,
                provider: info.id.clone(),
                created_schema: created,
                sessions,
                millis: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            }),
            Err(problem) => failed(problem),
        }
    }

    /// `history/copy`: the sessions of `from` that `copy` names, written into `to`.
    ///
    /// # Errors
    ///
    /// A store cannot be opened or written, or a conflict was asked to fail the copy; the sessions copied before it stay.
    pub(crate) fn copy_answer(&self, copy: &Copy<'_>) -> Result<Value, String> {
        if let (Place::Named(from), Place::Named(to)) = (copy.from, copy.to)
            && from == to
        {
            return Err("a copy is from one store to another".to_owned());
        }
        let (source, source_info, _) = self.open_place(copy.from, false)?;
        // A dry run into a place that does not exist yet holds nothing, so everything would be copied.
        let (target, to_primary, keeps_bytes) = if copy.dry_run {
            match self.open_place(copy.to, false) {
                Ok((db, info, primary)) => (Some(db), primary, info.can(CAP_BLOBS)),
                Err(_) => (None, false, false),
            }
        } else {
            let (db, primary, info) = self.writing_to(copy.to)?;
            (Some(db), primary, info.can(CAP_BLOBS))
        };
        let mut by_digest = 0_usize;
        let wanted = match &copy.ids {
            Some(ids) => {
                let mut found = Vec::new();
                for id in ids {
                    if let Some(row) = find_session(&*source, id)? {
                        found.push(row);
                    }
                }
                found
            }
            None => sessions_of(&*source, Vec::new())?,
        };
        let mut imported = Vec::new();
        let mut skipped = Vec::new();
        let mut failed = Vec::new();
        for row in wanted {
            let id = text(&row, "id").unwrap_or_default().to_owned();
            let title = text(&row, "title").map(str::to_owned);
            let outcome = self.copy_one(
                &row,
                &*source,
                source_info.foreign,
                copy,
                &Target {
                    db: target.as_ref(),
                    primary: to_primary,
                    keeps_bytes,
                },
                &mut by_digest,
            );
            let entry = Copied {
                id: id.clone(),
                title: title.clone(),
                why: None,
            };
            match outcome {
                Ok(true) => imported.push(entry),
                Ok(false) => skipped.push(Copied {
                    why: Some("it is already there".to_owned()),
                    ..entry
                }),
                Err(problem)
                    if copy.on_conflict == Conflict::Fail && problem.starts_with("conflict") =>
                {
                    return Err(format!("{id} is already in {}", copy.to.label()));
                }
                Err(problem) => failed.push(Copied {
                    why: Some(problem),
                    ..entry
                }),
            }
        }
        if let Some(target) = &target {
            if to_primary && !copy.dry_run {
                let (sessions, total) = held_in(target);
                let mut counts = self.counts();
                counts.sessions = sessions;
                counts.total = total;
            }
            if !to_primary {
                let _ = target.release();
            }
        }
        Ok(shown(&CopyAnswer {
            from: copy.from.label().to_owned(),
            to: copy.to.label().to_owned(),
            dry_run: copy.dry_run,
            imported,
            skipped,
            failed,
            attachment_by_digest: by_digest,
        }))
    }

    /// Copies one session; false when the target has it and the copy leaves it. An error starting `conflict` is a session the
    /// target has that a failing copy refuses.
    fn copy_one(
        &self,
        row: &Row,
        source: &dyn HistoryDb,
        foreign: bool,
        copy: &Copy<'_>,
        to: &Target<'_>,
        by_digest: &mut usize,
    ) -> Result<bool, String> {
        let (target, to_primary, keeps_bytes) = (to.db, to.primary, to.keeps_bytes);
        let id = text(row, "id").ok_or("a session with no id")?;
        let mut held = match target {
            Some(target) => find_session(&**target, id)?,
            None => None,
        };
        if let Some(target) = target.filter(|_| held.is_none())
            && let (Some(entry), Some(session)) = (text(row, "entry"), text(row, "agent_session"))
            && !entry.is_empty()
        {
            held = sessions_of(
                &**target,
                vec![
                    Cond::eq("entry", Cell::text(entry)),
                    Cond::eq("agent_session", Cell::text(session)),
                ],
            )?
            .into_iter()
            .next();
        }
        if held.is_some() && copy.on_conflict != Conflict::Replace {
            return if copy.on_conflict == Conflict::Fail {
                Err("conflict".to_owned())
            } else {
                Ok(false)
            };
        }
        let Some(target) = target.filter(|_| !copy.dry_run) else {
            return Ok(true);
        };
        let size = u64::try_from(int(row, "bytes")).unwrap_or(0);
        if to_primary {
            let counts = self.counts();
            let (sessions, total) = if held.is_some() {
                (counts.sessions, counts.total)
            } else {
                (counts.sessions + 1, counts.total)
            };
            if sessions > self.config.max_sessions {
                return Err("max_sessions is reached".to_owned());
            }
            if size > self.config.max_session_bytes {
                return Err("max_session_bytes is reached".to_owned());
            }
            if total.saturating_add(size) > self.config.max_total_bytes {
                return Err("max_total_bytes is reached".to_owned());
            }
        }
        let mut ops = Vec::new();
        if let Some(held) = &held {
            let held_id = text(held, "id").unwrap_or(id);
            ops.extend(removal(held_id));
        }
        let mut session = row.clone();
        if foreign {
            session.insert("origin".to_owned(), Cell::text("imported"));
            session.insert("imported_from".to_owned(), Cell::text(copy.from.label()));
        }
        ops.push(Change::Insert {
            table: schema::SESSIONS.to_owned(),
            row: session,
        });
        let by_session = |table: &str, column: &str, order: Vec<Order>| {
            read_all(source, table, vec![Cond::eq(column, Cell::text(id))], order)
        };
        let mut tables = vec![
            (schema::TURNS, vec![Order::asc("no")]),
            (schema::EVENTS, vec![Order::asc("seq")]),
        ];
        if copy.attachments != Bytes::Skip {
            tables.push((schema::EVENT_ATTACHMENTS, Vec::new()));
        }
        for (table, order) in tables {
            for each in by_session(table, "session_id", order)? {
                ops.push(Change::Insert {
                    table: table.to_owned(),
                    row: each,
                });
            }
        }
        let shas = if copy.attachments == Bytes::Skip {
            Vec::new()
        } else {
            attachments_of(source, id)
        };
        if !shas.is_empty() {
            let cells = shas.iter().map(|sha| Cell::text(sha.as_str())).collect();
            for mut each in read_all(
                source,
                schema::ATTACHMENTS,
                vec![Cond::any_of("sha256", cells)],
                Vec::new(),
            )? {
                // Bytes go only where they are kept, and never over bytes the target already holds.
                if each.get("data").is_some_and(|data| !data.is_null())
                    && (copy.attachments == Bytes::Digest || !keeps_bytes)
                {
                    each.remove("data");
                    *by_digest += 1;
                    let sha = text(&each, "sha256").unwrap_or_default().to_owned();
                    let held = target
                        .count(
                            Select::new(schema::ATTACHMENTS, 1)
                                .filtered(all_of(vec![Cond::eq("sha256", Cell::text(sha))])),
                        )
                        .is_ok_and(|n| n > 0);
                    if held {
                        continue;
                    }
                }
                ops.push(Change::Upsert {
                    table: schema::ATTACHMENTS.to_owned(),
                    row: each,
                });
            }
        }
        target.write(Write { ops }).map_err(why)?;
        Ok(true)
    }

    /// `history/sessions`: one page of the sessions `place` holds, newest first, narrowed to a harness and to titles and folders
    /// that hold a text. Titles and folders only, never what was said.
    ///
    /// # Errors
    ///
    /// The store cannot be opened or read.
    pub(crate) fn sessions_answer(
        &self,
        place: Place<'_>,
        harness: Option<&str>,
        text: Option<&str>,
        limit: u32,
        after: Option<String>,
    ) -> Result<Value, String> {
        let (db, _, primary) = self.open_place(place, false)?;
        let mut filter = Vec::new();
        if let Some(harness) = harness {
            filter.push(Cond::eq("harness", Cell::text(harness)));
        }
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            filter.push(Cond::new("title", Op::Contains, Cell::text(text)));
        }
        let mut select = Select::new(schema::SESSIONS, limit)
            .filtered(all_of(filter))
            .ordered(vec![Order::desc("updated_at"), Order::asc("id")]);
        select.columns = [
            "id",
            "entry",
            "agent_session",
            "harness",
            "title",
            "cwd",
            "updated_at",
            "bytes",
            "turns",
            "origin",
        ]
        .map(str::to_owned)
        .to_vec();
        select.after = after;
        let rows = db.select(select).map_err(why);
        if !primary {
            let _ = db.release();
        }
        let rows = rows?;
        let sessions: Vec<SessionRow> = maps(&rows)
            .iter()
            .map(|row| {
                let cleaned = |column: &str| text_of(row, column).map(clean);
                SessionRow {
                    id: text_of(row, "id"),
                    entry: text_of(row, "entry"),
                    session: text_of(row, "agent_session"),
                    harness: text_of(row, "harness"),
                    title: cleaned("title"),
                    cwd: cleaned("cwd"),
                    updated: int(row, "updated_at"),
                    bytes: int(row, "bytes"),
                    turns: int(row, "turns"),
                    origin: text_of(row, "origin"),
                }
            })
            .collect();
        Ok(shown(&SessionsPage {
            sessions,
            next: rows.next,
        }))
    }

    /// `history/sql`: one read-only statement in the dialect of the store `place`, which must have the capability `sql`. Answers at most
    /// `max_rows` rows; the values are JSON (bytes as `{"base64": ...}`).
    ///
    /// # Errors
    ///
    /// The store cannot be opened, has no SQL, or refuses the statement.
    pub(crate) fn sql_answer(
        &self,
        place: Place<'_>,
        text: &str,
        params: &[Value],
        max_rows: usize,
    ) -> Result<Value, String> {
        let (db, info, primary) = self.open_place(place, false)?;
        let result = if info.can(CAP_SQL) {
            let params = params
                .iter()
                .map(cell_of_json)
                .collect::<Result<Vec<_>, _>>()?;
            db.sql(Sql {
                text: text.to_owned(),
                params,
            })
            .map_err(why)
        } else {
            Err(format!("{} has no sql", place.label()))
        };
        if !primary {
            let _ = db.release();
        }
        let rows = result?;
        let truncated = rows.rows.len() > max_rows;
        let shown: Vec<Value> = rows
            .rows
            .iter()
            .take(max_rows)
            .map(|row| Value::Array(row.iter().map(json_of_cell).collect()))
            .collect();
        Ok(self::shown(&SqlAnswer {
            dialect: info.dialect.clone(),
            columns: rows.columns,
            rows: shown,
            truncated,
        }))
    }

    /// `history/delete`: removes the sessions `ids` name (their `sessions.id`) from the primary store with everything that hangs off
    /// them. Answers the ones removed and the ones the store does not hold.
    ///
    /// # Errors
    ///
    /// The store is off, read-only or refused the write.
    pub(crate) fn delete_answer(&self, ids: &[String]) -> Result<Value, String> {
        let db = self.writable_db().map_err(|_| {
            self.notice
                .clone()
                .unwrap_or_else(|| "sessions are kept nowhere".to_owned())
        })?;
        let mut deleted = Vec::new();
        let mut missing = Vec::new();
        for id in ids {
            if find_session(&**db, id)?.is_none() {
                missing.push(id.clone());
                continue;
            }
            let shas = attachments_of(&**db, id);
            let mut ops = removal(id);
            db.write(Write { ops: ops.clone() }).map_err(why)?;
            ops.clear();
            ops.extend(orphans(&**db, &shas));
            if !ops.is_empty() {
                db.write(Write { ops }).map_err(why)?;
            }
            deleted.push(id.clone());
        }
        let (sessions, total) = held_in(db);
        let mut counts = self.counts();
        counts.sessions = sessions;
        counts.total = total;
        Ok(shown(&Deleted { deleted, missing }))
    }
}

/// A statement's parameter, from JSON: null, a boolean, a number or text.
fn cell_of_json(value: &Value) -> Result<Cell, String> {
    match value {
        Value::Null => Ok(Cell::Null),
        Value::Bool(flag) => Ok(Cell::bool(*flag)),
        Value::Number(number) => number
            .as_i64()
            .map(Cell::int)
            .or_else(|| number.as_f64().map(Cell::real))
            .ok_or_else(|| "a parameter is a number the store cannot hold".to_owned()),
        Value::String(text) => Ok(Cell::text(text.as_str())),
        _ => Err("a parameter is null, true or false, a number or text".to_owned()),
    }
}

/// A value of a row as JSON.
fn json_of_cell(cell: &Cell) -> Value {
    match cell {
        Cell::Null => Value::Null,
        Cell::Bool { value } => json!(value),
        Cell::Int { value } => json!(value),
        Cell::Real { value } => json!(value),
        Cell::Text { value } => json!(value),
        Cell::Json { value } => serde_json::from_str(value).unwrap_or_else(|_| json!(value)),
        Cell::Bytes { .. } => json!({
            "base64": data_encoding::BASE64.encode(&cell.as_bytes().unwrap_or_default()),
        }),
    }
}

/// The session `history/test` writes: one turn.
fn sample(id: &str) -> Document {
    let mut doc = Document::new(Header::new(id, Origin::new("canoa-test")));
    doc.lines
        .push(Line::prompt(vec![json!({"type": "text", "text": "test"})]));
    doc.lines.push(Line::update(json!({
        "sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "test"},
    })));
    doc.lines
        .push(Line::turn_end(Stop::Acp(StopReason::EndTurn)));
    doc
}
