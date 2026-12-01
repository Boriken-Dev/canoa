//! The opened database: the structured calls of the kind compiled to SQLite's dialect, every value bound and never spliced in.

#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the connections are kept behind a std lock"
)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use canoa::history_store::sql::{
    Params, aggregate_statement, change_statement, find, select_statement, table_json, table_of,
    where_clause,
};
use canoa::history_store::{
    Aggregate, Cell, ColumnType, Compacted, HistoryDb, IndexInfo, Migration, Rows, SchemaState,
    Select, Sql, Stats, Step, StoreError, TableInfo, Write, Written, check_filter, next_cursor,
    plan_select,
};
use coqui_acp_api::guatiao::library::ProviderError;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params_from_iter};

use crate::SqliteDialect;
use crate::dialect::{SEARCH_COLUMN, SEARCH_TABLE};

/// How the file is made durable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Journal {
    /// A write-ahead log: readers and the writer do not wait for each other.
    Wal,
    /// A rollback journal.
    Delete,
}

/// How often SQLite waits for the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Synchronous {
    /// Never.
    Off,
    /// At the moments that matter for a log.
    Normal,
    /// After every transaction.
    Full,
}

/// What an open takes, after the settings are read.
#[derive(Debug, Clone)]
pub struct Options {
    /// The database file.
    pub path: PathBuf,
    /// How long a writer waits for another, in milliseconds.
    pub busy_timeout_ms: u64,
    /// The journal.
    pub journal: Journal,
    /// The synchronous setting.
    pub synchronous: Synchronous,
    /// Open without the right to change it.
    pub read_only: bool,
    /// Create the file and the schema table when they are missing.
    pub create: bool,
    /// The most bytes of rows one reply holds.
    pub reply_bytes: usize,
}

struct Inner {
    conn: Connection,
    reader: Option<Connection>,
    cache: Option<(i64, Arc<Vec<TableInfo>>)>,
}

/// An opened SQLite database.
pub struct SqliteDb {
    inner: Mutex<Option<Inner>>,
    path: PathBuf,
    read_only: bool,
    busy_ms: u64,
    reply_bytes: usize,
}

impl core::fmt::Debug for SqliteDb {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SqliteDb")
            .field("path", &self.path)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

fn store_error(error: &rusqlite::Error, busy_ms: u64) -> StoreError {
    use rusqlite::ErrorCode as Code;
    let text = error.to_string();
    match error {
        rusqlite::Error::SqliteFailure(failure, _) => match failure.code {
            Code::DatabaseBusy | Code::DatabaseLocked => StoreError::Busy {
                why: "another writer holds the database".to_owned(),
                retry_ms: busy_ms.max(1),
            },
            Code::ConstraintViolation => StoreError::Conflict(text),
            Code::DiskFull => StoreError::Full("the disk is full".to_owned()),
            Code::NotADatabase | Code::DatabaseCorrupt => {
                StoreError::Corrupt("the file is not a readable database".to_owned())
            }
            Code::ReadOnly => StoreError::ReadOnly("the database is read-only".to_owned()),
            Code::CannotOpen => StoreError::Gone("the database file cannot be opened".to_owned()),
            _ => StoreError::Internal(text),
        },
        _ => StoreError::Internal(text),
    }
}

fn is_ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn quote(name: &str) -> String {
    format!("\"{name}\"")
}

const fn sql_type(kind: ColumnType) -> &'static str {
    match kind {
        ColumnType::Text | ColumnType::Json => "TEXT",
        ColumnType::Int | ColumnType::Bool => "INTEGER",
        ColumnType::Real => "REAL",
        ColumnType::Blob => "BLOB",
    }
}

fn value_of(cell: &Cell) -> Value {
    match cell {
        Cell::Null => Value::Null,
        Cell::Bool { value } => Value::Integer(i64::from(*value)),
        Cell::Int { value } => Value::Integer(*value),
        Cell::Real { value } => Value::Real(*value),
        Cell::Text { value } | Cell::Json { value } => Value::Text(value.clone()),
        Cell::Bytes { .. } => Value::Blob(cell.as_bytes().unwrap_or_default()),
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "an integer stored in a real column"
)]
fn cell_of(kind: Option<ColumnType>, value: ValueRef<'_>) -> Cell {
    match value {
        ValueRef::Null => Cell::Null,
        ValueRef::Integer(i) => match kind {
            Some(ColumnType::Bool) => Cell::bool(i != 0),
            Some(ColumnType::Real) => Cell::real(i as f64),
            _ => Cell::int(i),
        },
        ValueRef::Real(f) => Cell::real(f),
        ValueRef::Text(bytes) => {
            let text = String::from_utf8_lossy(bytes).into_owned();
            if kind == Some(ColumnType::Json) {
                Cell::json(text)
            } else {
                Cell::text(text)
            }
        }
        ValueRef::Blob(bytes) => Cell::bytes(bytes.to_vec()),
    }
}

impl SqliteDb {
    /// Opens the database `options` describe.
    ///
    /// # Errors
    ///
    /// The file cannot be opened, is not a database, or has no schema when `create` is false.
    pub fn open(options: &Options) -> Result<Self, StoreError> {
        let busy_ms = options.busy_timeout_ms;
        let fail = |e: &rusqlite::Error| store_error(e, busy_ms);
        let exists = options.path.exists();
        if !exists && !options.create {
            return Err(StoreError::Gone(
                "the database file is not there".to_owned(),
            ));
        }
        if !exists && let Some(parent) = options.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|_| StoreError::Gone("the database folder cannot be made".to_owned()))?;
        }
        if !exists {
            make_private(&options.path)?;
        }
        let flags = if options.read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        } | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(&options.path, flags).map_err(|e| fail(&e))?;
        conn.busy_timeout(Duration::from_millis(busy_ms))
            .map_err(|e| fail(&e))?;
        conn.pragma_update(None, "foreign_keys", "OFF")
            .map_err(|e| fail(&e))?;
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| fail(&e))?;
        if !options.read_only {
            let journal = match options.journal {
                Journal::Wal => "WAL",
                Journal::Delete => "DELETE",
            };
            conn.pragma_update_and_check(None, "journal_mode", journal, |row| {
                row.get::<_, String>(0)
            })
            .map_err(|e| fail(&e))?;
            let sync = match options.synchronous {
                Synchronous::Off => "OFF",
                Synchronous::Normal => "NORMAL",
                Synchronous::Full => "FULL",
            };
            conn.pragma_update(None, "synchronous", sync)
                .map_err(|e| fail(&e))?;
        }
        if version == 0 && !options.create {
            return Err(StoreError::Corrupt(
                "the database holds no schema".to_owned(),
            ));
        }
        let reader = if options.read_only {
            None
        } else {
            let reader = Connection::open_with_flags(
                &options.path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|e| fail(&e))?;
            reader
                .busy_timeout(Duration::from_millis(busy_ms))
                .map_err(|e| fail(&e))?;
            Some(reader)
        };
        let db = Self {
            inner: Mutex::new(Some(Inner {
                conn,
                reader,
                cache: None,
            })),
            path: options.path.clone(),
            read_only: options.read_only,
            busy_ms,
            reply_bytes: options.reply_bytes.max(1),
        };
        Ok(db)
    }

    fn with<T>(
        &self,
        run: impl FnOnce(&mut Inner) -> Result<T, StoreError>,
    ) -> Result<T, ProviderError> {
        let mut guard: MutexGuard<'_, Option<Inner>> =
            self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let inner = guard
            .as_mut()
            .ok_or_else(|| StoreError::Gone("the database is closed".to_owned()))?;
        Ok(run(inner)?)
    }

    fn tables(&self, inner: &mut Inner) -> Result<Arc<Vec<TableInfo>>, StoreError> {
        let busy = self.busy_ms;
        let fail = move |e: rusqlite::Error| store_error(&e, busy);
        let schema_version: i64 = inner
            .conn
            .pragma_query_value(None, "schema_version", |row| row.get(0))
            .map_err(fail)?;
        if let Some((have, tables)) = &inner.cache
            && *have == schema_version
        {
            return Ok(Arc::clone(tables));
        }
        let present: bool = inner
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?)",
                [crate::HELD],
                |row| row.get(0),
            )
            .map_err(fail)?;
        let mut found = Vec::new();
        if present {
            let mut stmt = inner
                .conn
                .prepare(&format!("SELECT info FROM {} ORDER BY rowid", crate::HELD))
                .map_err(fail)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(fail)?;
            for text in rows {
                let text = text.map_err(fail)?;
                found.push(table_of(&text).ok_or_else(|| {
                    StoreError::Corrupt("a table's description cannot be read".to_owned())
                })?);
            }
        }
        let tables = Arc::new(found);
        inner.cache = Some((schema_version, Arc::clone(&tables)));
        Ok(tables)
    }

    fn writable(&self) -> Result<(), StoreError> {
        if self.read_only {
            Err(StoreError::ReadOnly(
                "the database was opened read-only".to_owned(),
            ))
        } else {
            Ok(())
        }
    }

    fn migrate_in(&self, inner: &mut Inner, migration: &Migration) -> Result<(), StoreError> {
        self.writable()?;
        let busy = self.busy_ms;
        let fail = move |e: rusqlite::Error| store_error(&e, busy);
        let mut tables: Vec<TableInfo> = (*self.tables(inner)?).clone();
        let tx = inner
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(fail)?;
        tx.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {} (name TEXT PRIMARY KEY, info TEXT NOT NULL)",
            crate::HELD
        ))
        .map_err(fail)?;
        for step in &migration.steps {
            match step {
                Step::CreateTable { table } => {
                    if tables.iter().any(|have| have.name == table.name) {
                        return Err(StoreError::Conflict(format!(
                            "the table {} exists",
                            table.name
                        )));
                    }
                    if !is_ident(&table.name)
                        || table.name.starts_with("sqlite_")
                        || table.name == crate::HELD
                        || table.columns.iter().any(|c| !is_ident(&c.name))
                    {
                        return Err(StoreError::Bad(format!(
                            "{:?} is not a name a table or column may have",
                            table.name
                        )));
                    }
                    if table.key.is_empty() || table.key.iter().any(|k| table.column(k).is_none()) {
                        return Err(StoreError::Bad(format!(
                            "the key of {} names a column it lacks",
                            table.name
                        )));
                    }
                    let columns: Vec<String> = table
                        .columns
                        .iter()
                        .map(|c| {
                            format!(
                                "{} {}{}",
                                quote(&c.name),
                                sql_type(c.kind),
                                if c.nullable { "" } else { " NOT NULL" }
                            )
                        })
                        .collect();
                    let key: Vec<String> = table.key.iter().map(|k| quote(k)).collect();
                    tx.execute_batch(&format!(
                        "CREATE TABLE {} ({}, PRIMARY KEY ({}))",
                        quote(&table.name),
                        columns.join(", "),
                        key.join(", ")
                    ))
                    .map_err(fail)?;
                    for index in &table.indexes {
                        create_index(&tx, &table.name, table, index, busy)?;
                    }
                    tables.push(table.clone());
                }
                Step::AddColumn { table, column } => {
                    if !column.nullable {
                        return Err(StoreError::Bad(
                            "a column added to a table may be null".to_owned(),
                        ));
                    }
                    if !is_ident(&column.name) {
                        return Err(StoreError::Bad(format!(
                            "{:?} is not a name a column may have",
                            column.name
                        )));
                    }
                    let info = tables
                        .iter_mut()
                        .find(|t| &t.name == table)
                        .ok_or_else(|| StoreError::Bad(format!("there is no table {table}")))?;
                    if info.column(&column.name).is_some() {
                        return Err(StoreError::Conflict(format!(
                            "the column {} exists",
                            column.name
                        )));
                    }
                    tx.execute_batch(&format!(
                        "ALTER TABLE {} ADD COLUMN {} {}",
                        quote(table),
                        quote(&column.name),
                        sql_type(column.kind)
                    ))
                    .map_err(fail)?;
                    info.columns.push(column.clone());
                }
                Step::CreateIndex { table, index } => {
                    let info = tables
                        .iter_mut()
                        .find(|t| &t.name == table)
                        .ok_or_else(|| StoreError::Bad(format!("there is no table {table}")))?;
                    create_index(&tx, table, info, index, busy)?;
                    info.indexes.push(index.clone());
                }
                Step::DropIndex { table, name } => {
                    let info = tables
                        .iter_mut()
                        .find(|t| &t.name == table)
                        .ok_or_else(|| StoreError::Bad(format!("there is no table {table}")))?;
                    if !info.indexes.iter().any(|i| &i.name == name) {
                        return Err(StoreError::Bad(format!("there is no index {name}")));
                    }
                    tx.execute_batch(&format!("DROP INDEX {}", quote(name)))
                        .map_err(fail)?;
                    info.indexes.retain(|i| &i.name != name);
                }
            }
        }
        if tables
            .iter()
            .any(|t| t.name == "events" && t.column(SEARCH_COLUMN).is_some())
        {
            ensure_search(&tx, busy)?;
        }
        for table in &tables {
            tx.execute(
                &format!(
                    "INSERT OR REPLACE INTO {} (name, info) VALUES (?, ?)",
                    crate::HELD
                ),
                [&table.name, &table_json(table)],
            )
            .map_err(fail)?;
        }
        tx.execute_batch(&format!("PRAGMA user_version = {}", migration.to_version))
            .map_err(fail)?;
        tx.commit().map_err(fail)?;
        inner.cache = None;
        Ok(())
    }

    fn select_in(&self, inner: &mut Inner, select: &Select) -> Result<Rows, StoreError> {
        let busy = self.busy_ms;
        let fail = move |e: rusqlite::Error| store_error(&e, busy);
        let tables = self.tables(inner)?;
        let info = find(&tables, &select.table)?;
        let plan = plan_select(info, select)?;
        if plan.empty {
            return Ok(Rows {
                columns: plan.columns,
                ..Rows::default()
            });
        }
        let compiled = select_statement(&SqliteDialect, info, &plan);
        let (sql, fetched, kinds) = (compiled.statement.text, compiled.fetched, compiled.kinds);
        let params: Vec<Value> = compiled.statement.params.iter().map(value_of).collect();
        let mut stmt = inner.conn.prepare_cached(&sql).map_err(fail)?;
        let mut rows = stmt.query(params_from_iter(params)).map_err(fail)?;
        let mut out: Vec<Vec<Cell>> = Vec::new();
        let mut last: Option<Vec<Cell>> = None;
        let mut bytes = 0_usize;
        let mut more = false;
        while let Some(row) = rows.next().map_err(fail)? {
            let cells: Vec<Cell> = kinds
                .iter()
                .enumerate()
                .map(|(at, kind)| row.get_ref(at).map_or(Cell::Null, |v| cell_of(*kind, v)))
                .collect();
            let size: usize = cells.iter().map(Cell::size).sum();
            if out.len() >= plan.limit || (!out.is_empty() && bytes + size > self.reply_bytes) {
                more = true;
                break;
            }
            bytes += size;
            last = Some(cells.clone());
            out.push(cells[..plan.columns.len()].to_vec());
        }
        let next = match (more, last) {
            (true, Some(cells)) => Some(next_cursor(&plan.order, &|name| {
                fetched
                    .iter()
                    .position(|c| c == name)
                    .and_then(|at| cells.get(at).cloned())
                    .unwrap_or(Cell::Null)
            })),
            _ => None,
        };
        Ok(Rows {
            columns: plan.columns,
            rows: out,
            next,
        })
    }

    fn aggregate_in(&self, inner: &mut Inner, aggregate: &Aggregate) -> Result<Rows, StoreError> {
        let busy = self.busy_ms;
        let fail = move |e: rusqlite::Error| store_error(&e, busy);
        let tables = self.tables(inner)?;
        let info = find(&tables, &aggregate.table)?;
        let (statement, kinds) = aggregate_statement(&SqliteDialect, info, aggregate)?;
        let sql = statement.text;
        let params: Vec<Value> = statement.params.iter().map(value_of).collect();
        let mut stmt = inner.conn.prepare_cached(&sql).map_err(fail)?;
        let mut rows = stmt.query(params_from_iter(params)).map_err(fail)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(fail)? {
            out.push(
                kinds
                    .iter()
                    .enumerate()
                    .map(|(at, kind)| row.get_ref(at).map_or(Cell::Null, |v| cell_of(*kind, v)))
                    .collect(),
            );
        }
        let mut columns = aggregate.group_by.clone();
        columns.extend(aggregate.figures.iter().map(|f| f.name.clone()));
        Ok(Rows {
            columns,
            rows: out,
            next: None,
        })
    }

    fn write_in(&self, inner: &mut Inner, write: &Write) -> Result<Written, StoreError> {
        self.writable()?;
        let busy = self.busy_ms;
        let fail = move |e: rusqlite::Error| store_error(&e, busy);
        let tables = self.tables(inner)?;
        let tx = inner
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(fail)?;
        let mut affected = 0_u64;
        for change in &write.ops {
            let statement = change_statement(&SqliteDialect, &tables, change)?;
            let values: Vec<Value> = statement.params.iter().map(value_of).collect();
            affected += tx
                .prepare_cached(&statement.text)
                .and_then(|mut stmt| stmt.execute(params_from_iter(values)))
                .map_err(fail)? as u64;
        }
        tx.commit().map_err(fail)?;
        Ok(Written { affected })
    }

    fn sql_in(&self, inner: &mut Inner, sql: &Sql) -> Result<Rows, StoreError> {
        let busy = self.busy_ms;
        let first = sql
            .text
            .trim_start()
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if first != "select" && first != "with" {
            return Err(StoreError::Bad(
                "only a SELECT or WITH statement runs".to_owned(),
            ));
        }
        let conn = inner.reader.as_ref().unwrap_or(&inner.conn);
        conn.pragma_update(None, "query_only", "ON")
            .map_err(|e| store_error(&e, busy))?;
        let mut stmt = conn
            .prepare(&sql.text)
            .map_err(|e| StoreError::Bad(format!("the statement is refused: {e}")))?;
        if !stmt.readonly() {
            return Err(StoreError::Bad(
                "the statement changes the database".to_owned(),
            ));
        }
        let columns: Vec<String> = stmt.column_names().map(ToOwned::to_owned).collect();
        let params: Vec<Value> = sql.params.iter().map(value_of).collect();
        let mut rows = stmt
            .query(params_from_iter(params))
            .map_err(|e| store_error(&e, busy))?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(|e| store_error(&e, busy))? {
            out.push(
                (0..columns.len())
                    .map(|at| row.get_ref(at).map_or(Cell::Null, |v| cell_of(None, v)))
                    .collect(),
            );
        }
        Ok(Rows {
            columns,
            rows: out,
            next: None,
        })
    }
}

/// The full-text index of `events.text` and the triggers that keep it, made once and filled from what the table already holds.
fn ensure_search(tx: &rusqlite::Transaction<'_>, busy: u64) -> Result<(), StoreError> {
    let fail = |e: rusqlite::Error| store_error(&e, busy);
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = ?)",
            [SEARCH_TABLE],
            |row| row.get(0),
        )
        .map_err(fail)?;
    if exists {
        return Ok(());
    }
    tx.execute_batch(&format!(
        "CREATE VIRTUAL TABLE {t} USING fts5(text, content='events', content_rowid='rowid');
         CREATE TRIGGER {t}_ai AFTER INSERT ON events BEGIN
           INSERT INTO {t}(rowid, text) VALUES (new.rowid, new.text);
         END;
         CREATE TRIGGER {t}_ad AFTER DELETE ON events BEGIN
           INSERT INTO {t}({t}, rowid, text) VALUES ('delete', old.rowid, old.text);
         END;
         CREATE TRIGGER {t}_au AFTER UPDATE ON events BEGIN
           INSERT INTO {t}({t}, rowid, text) VALUES ('delete', old.rowid, old.text);
           INSERT INTO {t}(rowid, text) VALUES (new.rowid, new.text);
         END;
         INSERT INTO {t}({t}) VALUES ('rebuild');",
        t = SEARCH_TABLE
    ))
    .map_err(fail)
}

fn create_index(
    tx: &rusqlite::Transaction<'_>,
    table: &str,
    info: &TableInfo,
    index: &IndexInfo,
    busy: u64,
) -> Result<(), StoreError> {
    if !is_ident(&index.name) || index.columns.is_empty() {
        return Err(StoreError::Bad(format!(
            "{:?} is not a name an index may have",
            index.name
        )));
    }
    if index.columns.iter().any(|c| info.column(c).is_none()) {
        return Err(StoreError::Bad(format!(
            "the index {} names a column the table lacks",
            index.name
        )));
    }
    let columns: Vec<String> = index.columns.iter().map(|c| quote(c)).collect();
    tx.execute_batch(&format!(
        "CREATE {}INDEX {} ON {} ({})",
        if index.unique { "UNIQUE " } else { "" },
        quote(&index.name),
        quote(table),
        columns.join(", ")
    ))
    .map_err(|e| store_error(&e, busy))
}

#[cfg(unix)]
fn make_private(path: &Path) -> Result<(), StoreError> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map(drop)
        .map_err(|_| StoreError::Gone("the database file cannot be made".to_owned()))
}

#[cfg(not(unix))]
fn make_private(_path: &Path) -> Result<(), StoreError> {
    // The home folder's own permissions protect the file.
    Ok(())
}

impl HistoryDb for SqliteDb {
    fn schema(&self) -> Result<SchemaState, ProviderError> {
        self.with(|inner| {
            let tables = self.tables(inner)?;
            let version: i64 = inner
                .conn
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .map_err(|e| store_error(&e, self.busy_ms))?;
            Ok(SchemaState {
                version: u32::try_from(version).unwrap_or(0),
                tables: (*tables).clone(),
            })
        })
    }

    fn migrate(&self, migration: Migration) -> Result<(), ProviderError> {
        self.with(|inner| self.migrate_in(inner, &migration))
    }

    fn select(&self, select: Select) -> Result<Rows, ProviderError> {
        self.with(|inner| self.select_in(inner, &select))
    }

    fn count(&self, select: Select) -> Result<u64, ProviderError> {
        self.with(|inner| {
            let tables = self.tables(inner)?;
            let info = find(&tables, &select.table)?;
            check_filter(info, &select.filter)?;
            let mut params = Params::default();
            let clause = where_clause(&SqliteDialect, &info.name, &select.filter, &mut params);
            let sql = format!("SELECT COUNT(*) FROM {}{clause}", quote(&info.name));
            let values: Vec<Value> = params.0.iter().map(value_of).collect();
            let n: i64 = inner
                .conn
                .prepare_cached(&sql)
                .and_then(|mut stmt| stmt.query_row(params_from_iter(values), |row| row.get(0)))
                .map_err(|e| store_error(&e, self.busy_ms))?;
            Ok(u64::try_from(n).unwrap_or(0))
        })
    }

    fn aggregate(&self, aggregate: Aggregate) -> Result<Rows, ProviderError> {
        self.with(|inner| self.aggregate_in(inner, &aggregate))
    }

    fn write(&self, write: Write) -> Result<Written, ProviderError> {
        self.with(|inner| self.write_in(inner, &write))
    }

    fn sql(&self, sql: Sql) -> Result<Rows, ProviderError> {
        self.with(|inner| self.sql_in(inner, &sql))
    }

    fn revision(&self) -> Result<String, ProviderError> {
        self.with(|inner| {
            let fail = |e: rusqlite::Error| store_error(&e, self.busy_ms);
            let data: i64 = inner
                .conn
                .pragma_query_value(None, "data_version", |row| row.get(0))
                .map_err(fail)?;
            let schema: i64 = inner
                .conn
                .pragma_query_value(None, "schema_version", |row| row.get(0))
                .map_err(fail)?;
            Ok(format!("{data}.{}.{schema}", inner.conn.total_changes()))
        })
    }

    fn stats(&self) -> Result<Stats, ProviderError> {
        self.with(|inner| {
            let fail = |e: rusqlite::Error| store_error(&e, self.busy_ms);
            let tables = self.tables(inner)?;
            let pages: i64 = inner
                .conn
                .pragma_query_value(None, "page_count", |row| row.get(0))
                .map_err(fail)?;
            let size: i64 = inner
                .conn
                .pragma_query_value(None, "page_size", |row| row.get(0))
                .map_err(fail)?;
            let mut rows = std::collections::BTreeMap::new();
            for table in tables.iter() {
                let n: i64 = inner
                    .conn
                    .query_row(
                        &format!("SELECT COUNT(*) FROM {}", quote(&table.name)),
                        [],
                        |row| row.get(0),
                    )
                    .map_err(fail)?;
                rows.insert(table.name.clone(), u64::try_from(n).unwrap_or(0));
            }
            Ok(Stats {
                bytes: u64::try_from(pages.saturating_mul(size)).ok(),
                rows,
            })
        })
    }

    fn compact(&self) -> Result<Compacted, ProviderError> {
        self.with(|inner| {
            self.writable()?;
            let fail = |e: rusqlite::Error| store_error(&e, self.busy_ms);
            let size = |path: &Path| {
                let main = std::fs::metadata(path).map_or(0, |m| m.len());
                let mut wal = path.as_os_str().to_owned();
                wal.push("-wal");
                main + std::fs::metadata(wal).map_or(0, |m| m.len())
            };
            let before = size(&self.path);
            inner
                .conn
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .map_err(fail)?;
            inner.conn.execute_batch("VACUUM").map_err(fail)?;
            Ok(Compacted {
                before,
                after: size(&self.path),
            })
        })
    }

    fn release(&self) -> Result<(), ProviderError> {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = None;
        Ok(())
    }
}
