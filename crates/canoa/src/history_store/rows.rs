//! A session history in the standard format as rows of the schema, and back.
//!
//! [`to_rows`] reads a [`Document`] into one `sessions` row, a `turns` row per turn, an `events` row per line and the
//! `attachments` the lines name. [`document_text`] joins a stored header and the stored lines back into the text of the same
//! document, so what went in comes out byte for byte (the header's digest, if it had one, is not kept: the body it named may grow;
//! [`Document::seal`] makes one again for an export).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use coqui_acp_history::{ATTACHMENT_META_KEY, Body, Document, HistoryError, Trigger, TurnRecord};
use serde_json::Value;

use super::schema::{ATTACHMENTS, EVENT_ATTACHMENTS, EVENTS, SESSIONS, TURNS};
use super::{Cell, Change, HistoryDb, StoreError};

type Row = BTreeMap<String, Cell>;

/// Where a history came from, which the standard format does not say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The host's entry (agent) the session ran under.
    pub entry: String,
    /// The agent's own id for the session.
    pub agent_session: String,
    /// `recorded`, `imported` or `moved`.
    pub origin: String,
    /// The adapter store the history was brought in from, when it was.
    pub imported_from: Option<String>,
    /// The time to use for what the history does not date, in milliseconds since the Unix epoch.
    pub now_ms: i64,
}

/// A history as rows.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentRows {
    /// The `sessions` row.
    pub session: Row,
    /// The `turns` rows, in order.
    pub turns: Vec<Row>,
    /// The `events` rows, in order.
    pub events: Vec<Row>,
    /// The `attachments` rows the lines name (known by digest only).
    pub attachments: Vec<Row>,
    /// The `event_attachments` rows.
    pub event_attachments: Vec<Row>,
}

impl DocumentRows {
    /// These rows for lines that follow `events` lines and `turns` turns the session already has: the line numbers, the turn numbers
    /// and the turns' line ranges move past them. The `sessions` row is left as it is.
    #[must_use]
    pub fn shifted(mut self, events: i64, turns: i64) -> Self {
        let bump = |row: &mut Row, column: &str, by: i64| {
            if let Some(n) = row.get(column).and_then(Cell::as_int) {
                row.insert(column.to_string(), Cell::int(n + by));
            }
        };
        for row in &mut self.events {
            bump(row, "seq", events);
            bump(row, "turn_no", turns);
        }
        for row in &mut self.turns {
            bump(row, "no", turns);
            bump(row, "first_seq", events);
            bump(row, "last_seq", events);
        }
        for row in &mut self.event_attachments {
            bump(row, "seq", events);
        }
        self
    }

    /// The writes that store this history: the session, then its turns, events and attachments, each as an `insert`.
    #[must_use]
    pub fn inserts(&self) -> Vec<Change> {
        let put = |table: &str, row: &Row| Change::Insert {
            table: table.to_string(),
            row: row.clone(),
        };
        let mut ops = Vec::new();
        ops.push(put(SESSIONS, &self.session));
        ops.extend(self.turns.iter().map(|r| put(TURNS, r)));
        ops.extend(self.events.iter().map(|r| put(EVENTS, r)));
        ops.extend(self.attachments.iter().map(|r| Change::Upsert {
            table: ATTACHMENTS.to_string(),
            row: r.clone(),
        }));
        ops.extend(
            self.event_attachments
                .iter()
                .map(|r| put(EVENT_ATTACHMENTS, r)),
        );
        ops
    }
}

fn millis(at: &str) -> Option<i64> {
    let parsed =
        time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).ok()?;
    i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000).ok()
}

fn row(cells: Vec<(&str, Cell)>) -> Row {
    cells.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn text_blocks(blocks: &[Value]) -> Option<String> {
    let parts: Vec<&str> = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// What a person would read of a line: a prompt's text, an agent or user message, a compaction's summary; not tool output, not thinking.
fn visible_text(body: &Body) -> Option<String> {
    match body {
        Body::Prompt { prompt } => text_blocks(prompt),
        Body::Update { update } => {
            let kind = update.get("sessionUpdate").and_then(Value::as_str)?;
            if !matches!(kind, "agent_message_chunk" | "user_message_chunk") {
                return None;
            }
            let content = update.get("content")?;
            (content.get("type").and_then(Value::as_str) == Some("text"))
                .then(|| {
                    content
                        .get("text")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .flatten()
        }
        Body::Compaction { summary, .. } => summary.clone(),
        _ => None,
    }
}

fn kind_of(body: &Body) -> Option<String> {
    match body {
        Body::Update { update } => update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .map(str::to_string),
        Body::Compaction { trigger, .. } => trigger.map(|t| {
            match t {
                Trigger::Auto => "auto",
                _ => "manual",
            }
            .to_string()
        }),
        _ => None,
    }
}

fn call_id(body: &Body) -> Option<String> {
    match body {
        Body::Update { update } => update
            .get("toolCallId")
            .and_then(Value::as_str)
            .map(str::to_string),
        Body::PermissionRequest { tool_call, .. } => tool_call
            .get("toolCallId")
            .and_then(Value::as_str)
            .map(str::to_string),
        Body::PermissionAnswer { tool_call_id, .. } => Some(tool_call_id.clone()),
        _ => None,
    }
}

/// The members that hold a block's bytes, base64 as ACP writes them: an image's or audio's `data`, an embedded resource's `blob`.
const BYTE_MEMBERS: [&str; 2] = ["data", "blob"];

/// The content of a body that can hold embedded bytes: a prompt's blocks and an update.
fn contents(body: &mut Body) -> Vec<&mut Value> {
    match body {
        Body::Prompt { prompt } => prompt.iter_mut().collect(),
        Body::Update { update } => alloc::vec![update],
        _ => Vec::new(),
    }
}

fn reference(sha: &str, bytes: usize) -> Value {
    serde_json::json!({"sha256": sha, "bytes": bytes})
}

/// The digest of `bytes`, as the format writes it: `sha256:` and 64 hexadecimal digits.
#[must_use]
pub fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    let hash = Sha256::digest(bytes);
    let mut text = String::from("sha256:");
    for byte in hash {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// Bytes a block carried that a line no longer does.
struct Moved {
    sha256: String,
    media_type: Option<String>,
    data: Vec<u8>,
}

fn walk_out(value: &mut Value, limit: usize, moved: &mut Vec<Moved>) {
    match value {
        Value::Array(items) => items
            .iter_mut()
            .for_each(|each| walk_out(each, limit, moved)),
        Value::Object(map) => {
            let media = map
                .get("mimeType")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let holder = BYTE_MEMBERS.into_iter().find(|member| {
                map.get(*member)
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.len() / 4 * 3 > limit)
                    && (media.is_some() || map.contains_key("uri"))
            });
            if let Some(member) = holder
                && let Some(data) = map
                    .get(member)
                    .and_then(Value::as_str)
                    .and_then(|text| data_encoding::BASE64.decode(text.as_bytes()).ok())
                && data.len() > limit
            {
                let sha256 = digest(&data);
                map.insert(member.to_owned(), Value::String(String::new()));
                let meta = map
                    .entry("_meta")
                    .or_insert_with(|| Value::Object(serde_json::Map::new()));
                if let Value::Object(meta) = meta {
                    meta.insert(
                        ATTACHMENT_META_KEY.to_owned(),
                        reference(&sha256, data.len()),
                    );
                }
                moved.push(Moved {
                    sha256,
                    media_type: media,
                    data,
                });
            }
            for (name, child) in map.iter_mut() {
                if name != "_meta" && !BYTE_MEMBERS.contains(&name.as_str()) {
                    walk_out(child, limit, moved);
                }
            }
        }
        _ => {}
    }
}

/// Takes the embedded bytes of more than `limit` out of `body`, leaving the format's reference to them.
fn move_out(body: &mut Body, limit: u64) -> Vec<Moved> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut moved = Vec::new();
    for content in contents(body) {
        walk_out(content, limit, &mut moved);
    }
    moved
}

/// The attachments a line's content names.
fn references(value: &Value, found: &mut Vec<(String, i64)>) {
    match value {
        Value::Array(items) => items.iter().for_each(|each| references(each, found)),
        Value::Object(map) => {
            let meta = map.get("_meta").and_then(|m| m.get(ATTACHMENT_META_KEY));
            if let (Some(sha), Some(bytes)) = (
                meta.and_then(|m| m.get("sha256")).and_then(Value::as_str),
                meta.and_then(|m| m.get("bytes")).and_then(Value::as_i64),
            ) {
                found.push((sha.to_string(), bytes));
            }
            map.iter()
                .filter(|(name, _)| name.as_str() != "_meta")
                .for_each(|(_, child)| references(child, found));
        }
        _ => {}
    }
}

fn attachments_of(body: &Body) -> Vec<(String, i64)> {
    let mut found = Vec::new();
    match body {
        Body::Prompt { prompt } => prompt
            .iter()
            .for_each(|block| references(block, &mut found)),
        Body::Update { update } => references(update, &mut found),
        _ => {}
    }
    found
}

/// What a history read back does with the bytes that were kept once by digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Attachments {
    /// Put them back in the blocks that left them out; a block whose bytes the store does not hold stays a reference.
    #[default]
    Embed,
    /// Leave the blocks as stored: the format's reference to the bytes, and no bytes.
    Digest,
}

impl Attachments {
    /// The word a control method takes.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "embed" => Some(Self::Embed),
            "digest" => Some(Self::Digest),
            _ => None,
        }
    }
}

/// Puts back into `value` the bytes `held` has for each block that carries the format's reference and no bytes. The reference goes
/// with them, so the block is as it was before [`to_rows_with`] took them out.
fn restore(value: &mut Value, held: &BTreeMap<String, Vec<u8>>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|each| restore(each, held)),
        Value::Object(map) => {
            let sha = map
                .get("_meta")
                .and_then(|m| m.get(ATTACHMENT_META_KEY))
                .and_then(|r| r.get("sha256"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            if let Some(sha) = sha
                && let Some(bytes) = held.get(&sha)
                && let Some(member) = BYTE_MEMBERS.into_iter().find(|member| {
                    map.get(*member)
                        .and_then(Value::as_str)
                        .is_some_and(str::is_empty)
                })
            {
                map.insert(
                    member.to_owned(),
                    Value::String(data_encoding::BASE64.encode(bytes)),
                );
                if let Some(Value::Object(meta)) = map.get_mut("_meta") {
                    meta.remove(ATTACHMENT_META_KEY);
                    if meta.is_empty() {
                        map.remove("_meta");
                    }
                }
            }
            for (name, child) in map.iter_mut() {
                if name != "_meta" {
                    restore(child, held);
                }
            }
        }
        _ => {}
    }
}

/// The digests of the attachments `document` names.
fn named_in(document: &mut Document) -> Vec<String> {
    let mut found = Vec::new();
    for line in &mut document.lines {
        for content in contents(&mut line.body) {
            references(content, &mut found);
        }
    }
    let mut shas: Vec<String> = found.into_iter().map(|(sha, _)| sha).collect();
    shas.sort();
    shas.dedup();
    shas
}

/// The bytes `db` holds for the attachments with the digests `shas`.
///
/// # Errors
///
/// The store refuses a read.
pub fn held_bytes(
    db: &dyn HistoryDb,
    shas: &[String],
) -> Result<BTreeMap<String, Vec<u8>>, StoreError> {
    use super::{Cond, Select, all_of};
    let mut held = BTreeMap::new();
    for chunk in shas.chunks(100) {
        let cells = chunk.iter().map(|sha| Cell::text(sha.as_str())).collect();
        let mut page = Select::new(ATTACHMENTS, 100)
            .filtered(all_of(alloc::vec![Cond::any_of("sha256", cells)]));
        page.columns = alloc::vec!["sha256".to_string(), "data".to_string()];
        loop {
            let rows = db.select(page.clone()).map_err(StoreError::from)?;
            for each in &rows.rows {
                if let (Some(sha), Some(data)) = (
                    each.first().and_then(Cell::as_text),
                    each.get(1).and_then(Cell::as_bytes),
                ) {
                    held.insert(sha.to_owned(), data);
                }
            }
            match rows.next {
                Some(next) => page.after = Some(next),
                None => break,
            }
        }
    }
    Ok(held)
}

/// Puts the bytes `db` holds back into `document`, in the blocks that name them by digest.
///
/// # Errors
///
/// The store refuses a read.
pub fn embed(db: &dyn HistoryDb, document: &mut Document) -> Result<(), StoreError> {
    let shas = named_in(document);
    if shas.is_empty() {
        return Ok(());
    }
    let held = held_bytes(db, &shas)?;
    if held.is_empty() {
        return Ok(());
    }
    for line in &mut document.lines {
        for content in contents(&mut line.body) {
            restore(content, &held);
        }
    }
    Ok(())
}

fn opt(value: Option<&str>) -> Cell {
    Cell::opt_text(value)
}

/// Reads `document` into rows.
///
/// # Errors
///
/// A line the format refuses, or a header that cannot be written.
pub fn to_rows(document: &Document, source: &Source) -> Result<DocumentRows, StoreError> {
    to_rows_with(document, source, None)
}

/// Reads `document` into rows, moving the bytes a block embeds out of its line when they are more than `attachment_bytes`: they are
/// kept once, by digest, as an `attachments` row with the bytes, and the line carries the format's reference
/// ([`ATTACHMENT_META_KEY`]) with the bytes left out. `None` moves nothing.
///
/// # Errors
///
/// A line the format refuses, or a header that cannot be written.
pub fn to_rows_with(
    document: &Document,
    source: &Source,
    attachment_bytes: Option<u64>,
) -> Result<DocumentRows, StoreError> {
    let fail = |e: HistoryError| {
        StoreError::Bad(format!("the history is not in the standard format: {e}"))
    };
    let summary = document.check().map_err(fail)?;
    let mut header = document.header.clone();
    header.digest = None;
    let header_text = header.to_line().map_err(fail)?;
    let id = header.id.clone();

    let mut events = Vec::new();
    let mut turns: Vec<Row> = Vec::new();
    let mut attachments: BTreeMap<String, Row> = BTreeMap::new();
    let mut event_attachments = Vec::new();
    let mut open: Option<usize> = None;
    // The header line and each line with its line feed: what the history takes written out.
    let mut total_bytes = i64::try_from(header_text.len() + 1).unwrap_or(i64::MAX);
    let mut last_at: Option<i64> = None;

    for (at, line) in document.lines.iter().enumerate() {
        let seq = i64::try_from(at + 1).unwrap_or(i64::MAX);
        let (json, moved) = match attachment_bytes {
            Some(limit) => {
                let mut shrunk = line.clone();
                let moved = move_out(&mut shrunk.body, limit);
                (shrunk.to_json().map_err(fail)?, moved)
            }
            None => (line.to_json().map_err(fail)?, Vec::new()),
        };
        let bytes = i64::try_from(json.len()).unwrap_or(i64::MAX);
        total_bytes += bytes + 1;
        let at_ms = line.at.as_deref().and_then(millis);
        if at_ms.is_some() {
            last_at = at_ms;
        }
        if matches!(line.body, Body::Prompt { .. }) && open.is_none() {
            turns.push(row(alloc::vec![
                ("session_id", Cell::text(&id)),
                (
                    "no",
                    Cell::int(i64::try_from(turns.len() + 1).unwrap_or(i64::MAX))
                ),
                ("first_seq", Cell::int(seq)),
                ("last_seq", Cell::int(seq)),
                ("bytes", Cell::int(0)),
                ("started_at", Cell::opt_int(at_ms)),
                ("ended_at", Cell::Null),
                ("stop", Cell::Null),
            ]));
            open = Some(turns.len() - 1);
        }
        let turn_no = open.map(|i| i64::try_from(i + 1).unwrap_or(i64::MAX));
        if let Some(i) = open {
            let turn = &mut turns[i];
            turn.insert("last_seq".into(), Cell::int(seq));
            let so_far = turn.get("bytes").and_then(Cell::as_int).unwrap_or(0);
            turn.insert("bytes".into(), Cell::int(so_far + bytes + 1));
            if let Body::TurnEnd { stop, .. } = &line.body {
                turn.insert("ended_at".into(), Cell::opt_int(at_ms));
                turn.insert("stop".into(), Cell::text(stop.name()));
                open = None;
            }
        }
        let mut named: Vec<(String, i64)> = attachments_of(&line.body);
        for each in moved {
            let size = i64::try_from(each.data.len()).unwrap_or(i64::MAX);
            attachments.insert(
                each.sha256.clone(),
                row(alloc::vec![
                    ("sha256", Cell::text(&each.sha256)),
                    ("bytes", Cell::int(size)),
                    ("media_type", Cell::opt_text(each.media_type.as_deref())),
                    ("data", Cell::bytes(each.data)),
                ]),
            );
            named.push((each.sha256, size));
        }
        for (sha, size) in named {
            attachments.entry(sha.clone()).or_insert_with(|| {
                row(alloc::vec![
                    ("sha256", Cell::text(&sha)),
                    ("bytes", Cell::int(size)),
                ])
            });
            event_attachments.push(row(alloc::vec![
                ("session_id", Cell::text(&id)),
                ("seq", Cell::int(seq)),
                ("sha256", Cell::text(sha)),
            ]));
        }
        events.push(row(alloc::vec![
            ("session_id", Cell::text(&id)),
            ("seq", Cell::int(seq)),
            ("method", Cell::text(line.body.method())),
            ("kind", Cell::opt_text(kind_of(&line.body).as_deref())),
            ("turn_no", Cell::opt_int(turn_no)),
            ("call_id", Cell::opt_text(call_id(&line.body).as_deref())),
            ("at", Cell::opt_text(line.at.as_deref())),
            ("at_ms", Cell::opt_int(at_ms)),
            ("bytes", Cell::int(bytes)),
            ("line", Cell::text(json)),
            ("text", Cell::opt_text(visible_text(&line.body).as_deref())),
        ]));
    }

    let created = header.created_at.as_deref().and_then(millis);
    let session = row(alloc::vec![
        ("id", Cell::text(&id)),
        ("entry", Cell::text(&source.entry)),
        ("agent_session", Cell::text(&source.agent_session)),
        ("harness", opt(Some(&header.origin.harness))),
        ("origin", Cell::text(&source.origin)),
        ("imported_from", opt(source.imported_from.as_deref())),
        ("cwd", opt(header.cwd.as_deref())),
        ("model", opt(header.model.as_deref())),
        ("mode", opt(header.mode.as_deref())),
        ("effort", opt(header.effort.as_deref())),
        (
            "acp_version",
            Cell::opt_int(header.acp_version.and_then(|v| i64::try_from(v).ok())),
        ),
        ("created_at", Cell::int(created.unwrap_or(source.now_ms))),
        (
            "updated_at",
            Cell::int(last_at.or(created).unwrap_or(source.now_ms))
        ),
        ("header", Cell::text(header_text)),
        (
            "redacted",
            header.redacted.as_ref().map_or(Cell::Null, |r| {
                Cell::json(format!(
                    "{{\"rules\":{},\"replaced\":{}}}",
                    r.rules, r.replaced
                ))
            }),
        ),
        (
            "turns",
            Cell::int(i64::try_from(summary.turns).unwrap_or(i64::MAX))
        ),
        (
            "events",
            Cell::int(i64::try_from(events.len()).unwrap_or(i64::MAX))
        ),
        ("bytes", Cell::int(total_bytes)),
        ("open_turn", Cell::bool(summary.open_turn)),
        ("last_stop", opt(summary.last_stop.map(|s| s.name()))),
    ]);
    Ok(DocumentRows {
        session,
        turns,
        events,
        attachments: attachments.into_values().collect(),
        event_attachments,
    })
}

/// The text of the history a stored `header` and its stored `lines` (each the line's JSON, in `seq` order) make.
#[must_use]
pub fn document_text<'a>(header: &str, lines: impl IntoIterator<Item = &'a str>) -> String {
    let mut text = String::from(header);
    text.push('\n');
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text
}

/// The [`Document`] a stored `header` and its stored `lines` make.
///
/// # Errors
///
/// A line the format refuses.
pub fn to_document<'a>(
    header: &str,
    lines: impl IntoIterator<Item = &'a str>,
) -> Result<Document, HistoryError> {
    document_text(header, lines).parse()
}

/// The history of the session `id`, read from the rows of `db`: the stored header, then every stored line in order.
///
/// # Errors
///
/// The store refuses a read, or what it holds is not a history of the format.
pub fn read_document(db: &dyn HistoryDb, id: &str) -> Result<Option<Document>, StoreError> {
    read_document_with(db, id, Attachments::Embed)
}

/// The history of the session `id`, read from the rows of `db`, with the bytes kept once by digest as `attachments` says.
///
/// # Errors
///
/// The store refuses a read, or what it holds is not a history of the format.
pub fn read_document_with(
    db: &dyn HistoryDb,
    id: &str,
    attachments: Attachments,
) -> Result<Option<Document>, StoreError> {
    use super::{Cond, Order, Select, all_of};
    let found = db
        .select(
            Select::new(SESSIONS, 1).filtered(all_of(alloc::vec![Cond::eq("id", Cell::text(id))])),
        )
        .map_err(StoreError::from)?;
    let Some(header) = found
        .get(0, "header")
        .and_then(Cell::as_text)
        .map(str::to_owned)
    else {
        return Ok(None);
    };
    let mut lines: Vec<String> = Vec::new();
    let mut page = Select::new(EVENTS, 1000)
        .filtered(all_of(alloc::vec![Cond::eq("session_id", Cell::text(id))]))
        .ordered(alloc::vec![Order::asc("seq")]);
    page.columns = alloc::vec!["line".to_string()];
    loop {
        let rows = db.select(page.clone()).map_err(StoreError::from)?;
        lines.extend(
            rows.rows
                .iter()
                .filter_map(|row| row.first().and_then(Cell::as_text).map(str::to_owned)),
        );
        match rows.next {
            Some(next) => page.after = Some(next),
            None => break,
        }
    }
    let mut document = to_document(&header, lines.iter().map(String::as_str))
        .map_err(|e| StoreError::Corrupt(format!("a stored history is not in the format: {e}")))?;
    if attachments == Attachments::Embed {
        embed(db, &mut document)?;
    }
    Ok(Some(document))
}

/// The columns of a `turns` row that a [`TurnRecord`] fills: who served the turn (harness, agent, account, model, effort, role, pool,
/// member, profile), how it came to be there (`why`, `moved_from`, `usage_known`), what it used, how long it ran and how it ended,
/// with the open `tags` as one JSON object. A figure the record does not know is null, never zero.
#[must_use]
pub fn turn_cells(record: &TurnRecord) -> Vec<(&'static str, Cell)> {
    let count =
        |value: Option<u64>| Cell::opt_int(value.map(|n| i64::try_from(n).unwrap_or(i64::MAX)));
    let outcome = record.outcome.as_ref();
    let tags = if record.tags.is_empty() {
        Cell::Null
    } else {
        Cell::json(serde_json::to_string(&record.tags).unwrap_or_default())
    };
    alloc::vec![
        ("recorded_at", Cell::int(record.at.saturating_mul(1000))),
        ("harness", Cell::opt_text(record.harness.as_deref())),
        ("agent", Cell::opt_text(record.agent.as_deref())),
        ("account", Cell::opt_text(record.account.as_deref())),
        ("model", Cell::opt_text(record.model.as_deref())),
        ("effort", Cell::opt_text(record.effort.as_deref())),
        ("role", Cell::opt_text(record.role.as_deref())),
        ("pool", Cell::opt_text(record.pool.as_deref())),
        ("member", Cell::opt_text(record.member.as_deref())),
        ("profile", Cell::opt_text(record.profile.as_deref())),
        ("why", Cell::opt_text(record.why.as_deref())),
        ("moved_from", Cell::opt_text(record.moved_from.as_deref())),
        (
            "usage_known",
            record.usage_known.map_or(Cell::Null, Cell::bool)
        ),
        ("tokens_input", count(record.tokens.and_then(|t| t.input))),
        ("tokens_output", count(record.tokens.and_then(|t| t.output))),
        ("tokens_cached", count(record.tokens.and_then(|t| t.cached))),
        ("cost_micros", count(record.cost.as_ref().map(|c| c.micros))),
        (
            "cost_currency",
            Cell::opt_text(record.cost.as_ref().map(|c| c.currency.as_str())),
        ),
        ("duration_ms", count(record.duration_ms)),
        (
            "limited",
            outcome.map_or(Cell::Null, |o| Cell::bool(o.limit))
        ),
        (
            "moved_on",
            outcome.map_or(Cell::Null, |o| Cell::bool(o.moved_on))
        ),
        ("tags", tags),
    ]
}

#[cfg(test)]
mod turn_tests {
    use coqui_acp_history::{Cost, Tokens, TurnOutcome, TurnRecord};

    use super::*;
    use crate::history_store::schema;

    #[test]
    fn every_column_a_record_fills_is_a_nullable_column_of_the_turns_table() {
        let table = schema::table(schema::TURNS).expect("the table");
        let mut record = TurnRecord::new(1_800_000_000);
        record.cost = Some(Cost::new(2500, "USD"));
        record.outcome = Some(TurnOutcome::default());
        for (column, _) in turn_cells(&record) {
            let found = table
                .columns
                .iter()
                .find(|each| each.name == column)
                .unwrap_or_else(|| panic!("the turns table has no column {column}"));
            assert!(found.nullable, "{column} may be unknown");
        }
    }

    #[test]
    fn what_the_record_does_not_say_is_null_and_never_zero() {
        let mut record = TurnRecord::new(1_800_000_000);
        let mut tokens = Tokens::new();
        tokens.output = Some(0);
        record.tokens = Some(tokens);
        let cells: BTreeMap<_, _> = turn_cells(&record).into_iter().collect();
        assert_eq!(cells["tokens_input"], Cell::Null);
        assert_eq!(
            cells["tokens_output"],
            Cell::int(0),
            "a reported zero is kept"
        );
        assert_eq!(cells["cost_micros"], Cell::Null);
        assert_eq!(cells["limited"], Cell::Null);
        assert_eq!(cells["tags"], Cell::Null);
    }
}
