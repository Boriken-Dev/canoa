//! The `jsonl` store: a folder of `NAME.jsonl` files, each file a table. A row is a line holding a JSON object, a column is one of
//! its top-level keys.
//!
//! It holds no canonical schema: it serves a log or an export a person wants to read as a table, and takes inserts into it. The
//! columns of a file are the keys of its first `sniff_lines` lines with the type they hold (`json` where lines disagree or a value is
//! an object or an array), unless the settings name them. Every table also has `_line`, the row's place in the file, which is its key
//! and so keeps a page boundary from moving.
//!
//! The rows are served by the in-memory store, rebuilt when the files change (by name, size and time). An insert only appends a
//! line. An update or a delete rewrites the table's file whole through a temporary file and a rename, and is refused for a file the
//! rewrite would damage: one with a line that is not an object, or a key the table has no column for.

#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, locks and clocks are std's"
)]

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};
use guatiao_intake::Form;
use serde_json::{Map, Value};

use super::memory::MemoryDb;
use super::{
    Access, AggFn, Aggregate, Cell, Change, ColumnInfo, ColumnType, Compacted, Figure, HistoryDb,
    HistoryStore, Migration, OpenRequest, Rows, SchemaState, Select, Sql, Stats, Step, StoreError,
    StoreInfo, TableInfo, Write, Written, is_valid_id,
};
use crate::reach::HostReach;

/// The id of the provider.
pub const ID: &str = "jsonl";

/// The folder, under the host's home, a store with no `path` reads.
pub const FOLDER: &str = "jsonl";

/// The column every table has: the row's place in its file, from 1.
pub const LINE: &str = "_line";

/// How many lines of a file name its columns unless the settings say.
pub const SNIFF_LINES: usize = 200;

/// The settings of the store.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, Default)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[allow(dead_code, reason = "read via schema/form generation and JSON parsing")]
struct JsonlSettings {
    #[schema(title = "Folder")]
    #[form(placeholder = "jsonl")]
    path: Option<String>,
    #[schema(advanced, title = "Lines read to find the columns")]
    sniff_lines: Option<u64>,
    #[schema(advanced, title = "Open read-only")]
    read_only: Option<bool>,
    #[schema(
        advanced,
        title = "Columns",
        description = "For each table, its columns and their types (text, int, real, bool, json); a table named here exists before its file does."
    )]
    columns: Option<BTreeMap<String, BTreeMap<String, String>>>,
}

type Signature = Vec<(String, u64, Option<SystemTime>)>;

/// What a file's lines say of a table and of what a rewrite would lose.
struct Loaded {
    info: TableInfo,
    rows: Vec<BTreeMap<String, Cell>>,
    /// A rewrite would lose something: a line that is not an object, or a key with no column.
    rewrite_loses: bool,
    /// The file ends with a line feed (or is empty).
    ends_clean: bool,
}

struct Snapshot {
    signature: Option<Signature>,
    db: MemoryDb,
    tables: BTreeMap<String, Loaded>,
}

/// An opened folder.
pub struct JsonlDb {
    dir: PathBuf,
    read_only: bool,
    sniff_lines: usize,
    declared: BTreeMap<String, BTreeMap<String, ColumnType>>,
    state: Mutex<Snapshot>,
}

impl core::fmt::Debug for JsonlDb {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("JsonlDb")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

fn io(error: &std::io::Error) -> StoreError {
    match error.kind() {
        std::io::ErrorKind::NotFound => StoreError::Gone("the folder is not there".to_owned()),
        std::io::ErrorKind::PermissionDenied => {
            StoreError::ReadOnly("the folder cannot be written".to_owned())
        }
        _ => StoreError::Internal("the folder cannot be read or written".to_owned()),
    }
}

/// The name of the table a file is, when it is one.
fn table_name(file: &str) -> Option<String> {
    let stem = file.strip_suffix(".jsonl")?;
    (is_valid_id_long(stem)).then(|| stem.to_owned())
}

fn is_valid_id_long(word: &str) -> bool {
    is_valid_id(word)
        || (!word.is_empty()
            && word.len() <= 64
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
}

fn signature(dir: &Path) -> Result<Signature, StoreError> {
    let mut found = Vec::new();
    for each in fs::read_dir(dir).map_err(|e| io(&e))?.flatten() {
        let name = each.file_name().to_string_lossy().into_owned();
        if table_name(&name).is_none() {
            continue;
        }
        if let Ok(meta) = each.metadata()
            && meta.is_file()
        {
            found.push((name, meta.len(), meta.modified().ok()));
        }
    }
    found.sort();
    Ok(found)
}

/// The type a value says a column is, joined with what earlier values said.
fn join(before: Option<ColumnType>, value: &Value) -> Option<ColumnType> {
    let now = match value {
        Value::Null => return before,
        Value::Bool(_) => ColumnType::Bool,
        Value::Number(number) if number.is_i64() || number.is_u64() => ColumnType::Int,
        Value::Number(_) => ColumnType::Real,
        Value::String(_) => ColumnType::Text,
        Value::Array(_) | Value::Object(_) => ColumnType::Json,
    };
    Some(match (before, now) {
        (None, now) => now,
        (Some(a), b) if a == b => a,
        (Some(ColumnType::Int), ColumnType::Real) | (Some(ColumnType::Real), ColumnType::Int) => {
            ColumnType::Real
        }
        _ => ColumnType::Json,
    })
}

/// The cell `value` is in a column of `kind`.
fn cell_of(kind: ColumnType, value: &Value) -> Cell {
    if value.is_null() {
        return Cell::Null;
    }
    match (kind, value) {
        (ColumnType::Json, value) => Cell::json(value.to_string()),
        (ColumnType::Text, Value::String(text)) => Cell::text(text.as_str()),
        (ColumnType::Text, value) => Cell::text(value.to_string()),
        (ColumnType::Int, Value::Number(n)) => n.as_i64().map_or(Cell::Null, Cell::int),
        (ColumnType::Real, Value::Number(n)) => n.as_f64().map_or(Cell::Null, Cell::real),
        (ColumnType::Bool, Value::Bool(flag)) => Cell::bool(*flag),
        (ColumnType::Blob, Value::String(text)) => data_encoding::BASE64
            .decode(text.as_bytes())
            .map_or(Cell::Null, Cell::bytes),
        _ => Cell::Null,
    }
}

/// The JSON a cell is in a line; none for null, which a line leaves out.
fn value_of(cell: &Cell) -> Option<Value> {
    match cell {
        Cell::Null => None,
        Cell::Bool { value } => Some(Value::Bool(*value)),
        Cell::Int { value } => Some(Value::from(*value)),
        Cell::Real { value } => serde_json::Number::from_f64(*value).map(Value::Number),
        Cell::Text { value } => Some(Value::String(value.clone())),
        Cell::Json { value } => {
            Some(serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.clone())))
        }
        Cell::Bytes { .. } => cell
            .as_bytes()
            .map(|bytes| Value::String(data_encoding::BASE64.encode(&bytes))),
    }
}

fn kind_named(name: &str) -> Option<ColumnType> {
    match name {
        "text" => Some(ColumnType::Text),
        "int" => Some(ColumnType::Int),
        "real" => Some(ColumnType::Real),
        "bool" => Some(ColumnType::Bool),
        "blob" => Some(ColumnType::Blob),
        "json" => Some(ColumnType::Json),
        _ => None,
    }
}

fn table_info(name: &str, columns: &[(String, ColumnType)]) -> TableInfo {
    let mut all = vec![ColumnInfo::new(LINE, ColumnType::Int)];
    all.extend(
        columns
            .iter()
            .map(|(column, kind)| ColumnInfo::nullable(column.as_str(), *kind)),
    );
    TableInfo {
        name: name.to_owned(),
        columns: all,
        key: vec![LINE.to_owned()],
        indexes: Vec::new(),
        requires: Vec::new(),
    }
}

impl JsonlDb {
    /// Opens the folder `dir`, made when `create` and it is missing.
    ///
    /// # Errors
    ///
    /// The folder is not there and is not to be made.
    pub fn open(
        dir: PathBuf,
        read_only: bool,
        create: bool,
        sniff_lines: usize,
        declared: BTreeMap<String, BTreeMap<String, ColumnType>>,
    ) -> Result<Self, StoreError> {
        if !dir.is_dir() {
            if create && !read_only {
                fs::create_dir_all(&dir).map_err(|e| io(&e))?;
            } else {
                return Err(StoreError::Gone("the folder is not there".to_owned()));
            }
        }
        Ok(Self {
            dir,
            read_only,
            sniff_lines,
            declared,
            state: Mutex::new(Snapshot {
                signature: None,
                db: MemoryDb::new(),
                tables: BTreeMap::new(),
            }),
        })
    }

    fn load(&self, name: &str) -> Loaded {
        let text = fs::read(self.dir.join(format!("{name}.jsonl"))).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let mut objects: Vec<Map<String, Value>> = Vec::new();
        let mut rewrite_loses = false;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            match serde_json::from_str::<Value>(line) {
                Ok(Value::Object(object)) => objects.push(object),
                _ => rewrite_loses = true,
            }
        }
        let columns: Vec<(String, ColumnType)> = if let Some(declared) = self.declared.get(name) {
            declared.iter().map(|(k, v)| (k.clone(), *v)).collect()
        } else {
            let mut found: Vec<(String, Option<ColumnType>)> = Vec::new();
            for object in objects.iter().take(self.sniff_lines) {
                for (key, value) in object {
                    if key == LINE || key.is_empty() {
                        continue;
                    }
                    if let Some(at) = found.iter().position(|(name, _)| name == key) {
                        found[at].1 = join(found[at].1, value);
                    } else {
                        found.push((key.clone(), join(None, value)));
                    }
                }
            }
            found
                .into_iter()
                .map(|(key, kind)| (key, kind.unwrap_or(ColumnType::Text)))
                .collect()
        };
        let info = table_info(name, &columns);
        let mut rows = Vec::new();
        for (at, object) in objects.iter().enumerate() {
            let mut row = BTreeMap::new();
            row.insert(
                LINE.to_owned(),
                Cell::int(i64::try_from(at + 1).unwrap_or(i64::MAX)),
            );
            for (key, kind) in &columns {
                row.insert(
                    key.clone(),
                    object.get(key).map_or(Cell::Null, |v| cell_of(*kind, v)),
                );
            }
            if object
                .keys()
                .any(|key| key == LINE || !columns.iter().any(|(column, _)| column == key))
            {
                rewrite_loses = true;
            }
            rows.push(row);
        }
        Loaded {
            info,
            rows,
            rewrite_loses,
            ends_clean: text.is_empty() || text.ends_with('\n'),
        }
    }

    fn refresh<'a>(
        &self,
        guard: &'a mut std::sync::MutexGuard<'_, Snapshot>,
    ) -> Result<&'a mut Snapshot, StoreError> {
        let now = signature(&self.dir)?;
        if guard.signature.as_ref() == Some(&now) {
            return Ok(&mut **guard);
        }
        let db = MemoryDb::new();
        let mut tables = BTreeMap::new();
        let mut names: Vec<String> = now
            .iter()
            .filter_map(|(file, _, _)| table_name(file))
            .collect();
        names.extend(self.declared.keys().cloned());
        names.sort();
        names.dedup();
        for name in names {
            let loaded = self.load(&name);
            db.migrate(Migration {
                to_version: 0,
                steps: vec![Step::CreateTable {
                    table: loaded.info.clone(),
                }],
            })
            .map_err(StoreError::from)?;
            db.write(Write {
                ops: loaded
                    .rows
                    .iter()
                    .map(|row| Change::Insert {
                        table: name.clone(),
                        row: row.clone(),
                    })
                    .collect(),
            })
            .map_err(StoreError::from)?;
            tables.insert(name, loaded);
        }
        guard.db = db;
        guard.tables = tables;
        guard.signature = Some(now);
        Ok(&mut **guard)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Snapshot> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn refuse_write(&self) -> Result<(), StoreError> {
        if self.read_only {
            Err(StoreError::ReadOnly(
                "the folder was opened read-only".to_owned(),
            ))
        } else {
            Ok(())
        }
    }

    /// The line a row is: its columns that hold a value, in the table's order.
    fn line_of(info: &TableInfo, row: &BTreeMap<String, Cell>) -> String {
        let mut object = Map::new();
        for column in info.columns.iter().filter(|c| c.name != LINE) {
            if let Some(value) = row.get(&column.name).and_then(value_of) {
                object.insert(column.name.clone(), value);
            }
        }
        Value::Object(object).to_string()
    }

    fn do_write(&self, write: &Write) -> Result<Written, StoreError> {
        self.refuse_write()?;
        let mut guard = self.lock();
        let snapshot = self.refresh(&mut guard)?;
        // An insert is appended when it only adds to the end; give each its place in the file.
        let mut next: BTreeMap<String, i64> = snapshot
            .tables
            .iter()
            .map(|(name, loaded)| {
                (
                    name.clone(),
                    i64::try_from(loaded.rows.len()).unwrap_or(i64::MAX),
                )
            })
            .collect();
        let mut ops = write.ops.clone();
        let mut appended: BTreeMap<String, Vec<BTreeMap<String, Cell>>> = BTreeMap::new();
        let mut rewrite: Vec<String> = Vec::new();
        for op in &mut ops {
            match op {
                Change::Insert { table, row } => {
                    let at = next
                        .get_mut(table.as_str())
                        .ok_or_else(|| StoreError::Bad(format!("there is no table {table}")))?;
                    *at += 1;
                    row.insert(LINE.to_owned(), Cell::int(*at));
                    appended.entry(table.clone()).or_default().push(row.clone());
                }
                Change::Upsert { table, .. } => rewrite.push(table.clone()),
                Change::Update { update } => rewrite.push(update.table.clone()),
                Change::Delete { table, .. } => rewrite.push(table.clone()),
            }
        }
        rewrite.sort();
        rewrite.dedup();
        for table in &rewrite {
            if snapshot
                .tables
                .get(table)
                .is_some_and(|loaded| loaded.rewrite_loses)
            {
                return Err(StoreError::Bad(format!(
                    "{table}.jsonl has lines or keys its table cannot hold, so it is only added to"
                )));
            }
        }
        let written = snapshot.db.write(Write { ops }).map_err(StoreError::from)?;
        for table in &rewrite {
            // Every row of the table, in its order, as it is now.
            let mut select = Select::new(table.as_str(), u32::MAX);
            select.order = vec![super::Order::asc(LINE)];
            let rows = snapshot.db.select(select).map_err(StoreError::from)?;
            let info = &snapshot.tables[table].info;
            let mut text = String::new();
            for at in 0..rows.rows.len() {
                let row: BTreeMap<String, Cell> = rows
                    .columns
                    .iter()
                    .cloned()
                    .zip(rows.rows[at].iter().cloned())
                    .collect();
                text.push_str(&Self::line_of(info, &row));
                text.push('\n');
            }
            let file = self.dir.join(format!("{table}.jsonl"));
            let temp = self.dir.join(format!("{table}.jsonl.part"));
            fs::write(&temp, text).map_err(|e| io(&e))?;
            fs::rename(&temp, &file).map_err(|e| io(&e))?;
            appended.remove(table);
        }
        for (table, rows) in appended {
            let info = &snapshot.tables[&table].info;
            let clean = snapshot.tables[&table].ends_clean;
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.dir.join(format!("{table}.jsonl")))
                .map_err(|e| io(&e))?;
            let mut text = String::new();
            if !clean {
                text.push('\n');
            }
            for row in &rows {
                text.push_str(&Self::line_of(info, row));
                text.push('\n');
            }
            file.write_all(text.as_bytes()).map_err(|e| io(&e))?;
        }
        snapshot.signature = None;
        Ok(written)
    }
}

impl HistoryDb for JsonlDb {
    fn schema(&self) -> Result<SchemaState, ProviderError> {
        let mut guard = self.lock();
        let snapshot = self.refresh(&mut guard)?;
        Ok(SchemaState {
            version: 0,
            tables: snapshot.tables.values().map(|t| t.info.clone()).collect(),
        })
    }

    fn migrate(&self, _migration: Migration) -> Result<(), ProviderError> {
        Err(StoreError::Unsupported(
            "a folder of tables is not migrated: its files are its tables".to_owned(),
        )
        .into())
    }

    fn select(&self, select: Select) -> Result<Rows, ProviderError> {
        let mut guard = self.lock();
        let snapshot = self.refresh(&mut guard)?;
        snapshot.db.select(select)
    }

    fn count(&self, select: Select) -> Result<u64, ProviderError> {
        let mut guard = self.lock();
        let snapshot = self.refresh(&mut guard)?;
        snapshot.db.count(select)
    }

    fn aggregate(&self, aggregate: Aggregate) -> Result<Rows, ProviderError> {
        let mut guard = self.lock();
        let snapshot = self.refresh(&mut guard)?;
        snapshot.db.aggregate(aggregate)
    }

    fn write(&self, write: Write) -> Result<Written, ProviderError> {
        Ok(self.do_write(&write)?)
    }

    fn sql(&self, _sql: Sql) -> Result<Rows, ProviderError> {
        Err(StoreError::Unsupported("a folder of tables has no sql".to_owned()).into())
    }

    fn revision(&self) -> Result<String, ProviderError> {
        let mut guard = self.lock();
        let snapshot = self.refresh(&mut guard)?;
        snapshot.db.revision()
    }

    fn stats(&self) -> Result<Stats, ProviderError> {
        let mut guard = self.lock();
        let snapshot = self.refresh(&mut guard)?;
        let mut stats = Stats::default();
        for name in snapshot.tables.keys() {
            let rows = snapshot.db.aggregate(Aggregate {
                table: name.clone(),
                filter: Vec::new(),
                group_by: Vec::new(),
                figures: vec![Figure::of(AggFn::Count, None, "n")],
            })?;
            let n = rows.get(0, "n").and_then(Cell::as_int).unwrap_or(0);
            stats
                .rows
                .insert(name.clone(), u64::try_from(n).unwrap_or(0));
        }
        stats.bytes = signature(&self.dir)
            .ok()
            .map(|files| files.iter().map(|(_, size, _)| size).sum());
        Ok(stats)
    }

    fn compact(&self) -> Result<Compacted, ProviderError> {
        Err(StoreError::Unsupported("a folder of tables has nothing to compact".to_owned()).into())
    }

    fn release(&self) -> Result<(), ProviderError> {
        Ok(())
    }
}

/// The provider of [`JsonlDb`].
#[derive(Debug, Default, Clone, Copy, Provider)]
#[provider(HistoryStore, id = "jsonl", crate = ::coqui_acp_api::guatiao)]
pub struct JsonlStore;

fn bad(why: &str) -> ProviderError {
    StoreError::Bad(why.to_owned()).into()
}

impl HistoryStore for JsonlStore {
    fn describe(&self) -> Result<StoreInfo, ProviderError> {
        let mut info = StoreInfo::new(ID, "JSON lines tables");
        "A folder of .jsonl files, each one a table.".clone_into(&mut info.summary);
        "A folder of .jsonl files: each file is a table, each line a row, each top-level key a column. Read a log or an export as \
         a table, and add rows to it; nothing about sessions is kept in it."
            .clone_into(&mut info.location);
        info.access = Access::ReadWrite;
        info.foreign = true;
        info.taking::<JsonlSettings>()
    }

    fn open(
        &self,
        request: OpenRequest,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn HistoryDb>, ProviderError> {
        let text = if request.settings.trim().is_empty() {
            "{}"
        } else {
            &request.settings
        };
        let map: Map<String, Value> =
            serde_json::from_str(text).map_err(|_| bad("the settings are not a JSON object"))?;
        if map
            .keys()
            .any(|key| !["path", "read_only", "sniff_lines", "columns"].contains(&key.as_str()))
        {
            return Err(bad(
                "the jsonl store takes `path`, `columns`, `sniff_lines` and `read_only`",
            ));
        }
        let home = PathBuf::from(&request.home);
        let dir = match map.get("path") {
            None | Some(Value::Null) => home.join(FOLDER),
            Some(Value::String(path)) if !path.trim().is_empty() => {
                let path = PathBuf::from(path);
                if path.is_absolute() {
                    path
                } else {
                    home.join(path)
                }
            }
            Some(_) => return Err(bad("path is text")),
        };
        let read_only = match map.get("read_only") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return Err(bad("read_only is true or false")),
        };
        let sniff_lines = match map.get("sniff_lines") {
            None | Some(Value::Null) => SNIFF_LINES,
            Some(value) => value
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| bad("sniff_lines is a whole number of at least 1"))?,
        };
        let mut declared = BTreeMap::new();
        match map.get("columns") {
            None | Some(Value::Null) => {}
            Some(Value::Object(tables)) => {
                for (table, columns) in tables {
                    let Value::Object(columns) = columns else {
                        return Err(bad("columns names, for each table, its columns"));
                    };
                    if !is_valid_id_long(table) {
                        return Err(bad("a table is 1 to 64 lower-case letters, digits and _"));
                    }
                    let mut list = BTreeMap::new();
                    for (column, kind) in columns {
                        let kind = kind.as_str().and_then(kind_named).ok_or_else(|| {
                            bad("a column's type is text, int, real, bool, blob or json")
                        })?;
                        if column == LINE || column.is_empty() {
                            return Err(bad("a column has a name, and not _line"));
                        }
                        list.insert(column.clone(), kind);
                    }
                    declared.insert(table.clone(), list);
                }
            }
            Some(_) => return Err(bad("columns names, for each table, its columns")),
        }
        Ok(JsonlDb::open(dir, read_only, request.create, sniff_lines, declared)?.into_object())
    }
}
