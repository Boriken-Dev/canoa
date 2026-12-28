//! The opened database: the structured calls of the kind over coqui-db's records, every value bound and never spliced in.
//!
//! The store keeps two schemas side by side. `canoa_catalog` holds one record per migration the host applied (the typed steps as they
//! were given), and `canoa_history` holds the host's tables, rebuilt from that catalog whenever it changes and attached to the same
//! store, so one write changes rows of both or neither.

#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the connections are kept behind a std lock"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use canoa::history_store::{
    Aggregate, Cell, ColumnType, Compacted, HistoryDb, Migration, Op, Rows, SchemaState, Select,
    Sql, Stats, Step, StoreError, TableInfo, Update, Write, Written, apply_migration, check_filter,
    normalize_cell, normalize_row,
};
use canoa::history_store::{Change, Filter as KindFilter};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_db::records::{
    AnyTable, Expr, Filter, Order, RecordSchema, Step as DbStep, Store, Table, TextSearch, Words,
};
use coqui_db::{Database, ErrorKind, Location, Value};
use guatiao::schema::{FieldBuilder, KindBuilder, SchemaBuilder, SchemaRef};
use guatiao::{Map, Value as Document};

use crate::{CATALOG, HELD};

/// The schema that holds the migrations, and the one that holds the host's tables.
const CATALOG_SCHEMA: &str = "canoa_catalog";
const HISTORY_SCHEMA: &str = "canoa_history";
/// The table the full-text index covers, and its column.
const SEARCH_TABLE: &str = "events";
const SEARCH_COLUMN: &str = "text";
/// More migrations than any store holds.
const MIGRATIONS: usize = 1 << 20;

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

/// The tables as the catalog describes them, and the records that read and write them.
pub(crate) struct Loaded {
    counter: i64,
    pub(crate) version: u32,
    pub(crate) tables: Vec<TableInfo>,
    pub(crate) records: BTreeMap<String, Table>,
}

impl Loaded {
    /// The table `name`.
    pub(crate) fn find(&self, name: &str) -> Result<(&TableInfo, &Table), StoreError> {
        self.tables
            .iter()
            .find(|table| table.name == name)
            .zip(self.records.get(name))
            .ok_or_else(|| StoreError::Bad(format!("there is no table {name}")))
    }
}

pub(crate) struct Inner {
    pub(crate) store: Store,
    catalog: Table<Migration>,
    loaded: Option<Arc<Loaded>>,
}

/// An opened SQLite database.
pub struct SqliteDb {
    inner: Mutex<Option<Inner>>,
    path: PathBuf,
    read_only: bool,
    pub(crate) busy_ms: u64,
    pub(crate) reply_bytes: usize,
}

impl core::fmt::Debug for SqliteDb {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SqliteDb")
            .field("path", &self.path)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

/// What a coqui-db error is to the kind's callers.
pub(crate) fn store_error(error: &coqui_db::Error, busy_ms: u64) -> StoreError {
    let text = error.to_string();
    match error.kind() {
        ErrorKind::Conflict => StoreError::Conflict(text),
        ErrorKind::TimedOut => StoreError::Busy {
            why: "another writer holds the database".to_owned(),
            retry_ms: busy_ms.max(1),
        },
        ErrorKind::InvalidData
        | ErrorKind::SchemaLacking
        | ErrorKind::SchemaNewer
        | ErrorKind::NoStore => StoreError::Corrupt(text),
        ErrorKind::PermissionDenied => StoreError::ReadOnly(text),
        ErrorKind::Unreachable | ErrorKind::InvalidLocation | ErrorKind::LogWaiting => {
            StoreError::Gone(text)
        }
        _ => StoreError::Internal(text),
    }
}

/// [`store_error`], for a call whose input a refusal of coqui-db is about.
pub(crate) fn input_error(error: &coqui_db::Error, busy_ms: u64) -> StoreError {
    match error.kind() {
        ErrorKind::Usage | ErrorKind::Unsupported => StoreError::Bad(error.to_string()),
        _ => store_error(error, busy_ms),
    }
}

fn is_ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// What a coqui-db value is for a cell of a column of `kind`.
#[allow(
    clippy::cast_precision_loss,
    reason = "an integer stored in a real column"
)]
// typed-boundary: free-form coqui-db's own value of a cell, a typed enum and not a document
pub(crate) fn cell_of(kind: Option<ColumnType>, value: Value) -> Cell {
    match value {
        Value::Null => Cell::Null,
        Value::Int(i) => match kind {
            Some(ColumnType::Bool) => Cell::bool(i != 0),
            Some(ColumnType::Real) => Cell::real(i as f64),
            _ => Cell::int(i),
        },
        Value::Real(f) => Cell::real(f),
        Value::Text(text) => {
            if kind == Some(ColumnType::Json) {
                Cell::json(text)
            } else {
                Cell::text(text)
            }
        }
        Value::Bytes(bytes) => Cell::bytes(bytes),
    }
}

/// What a cell is to coqui-db when it is compared with a column or bound as a parameter.
// typed-boundary: free-form coqui-db's own value of a cell, a typed enum and not a document
pub(crate) fn value_of(cell: &Cell) -> Value {
    match cell {
        Cell::Null => Value::Null,
        Cell::Bool { value } => Value::from(*value),
        Cell::Int { value } => Value::Int(*value),
        Cell::Real { value } => Value::Real(*value),
        Cell::Text { value } | Cell::Json { value } => Value::Text(value.clone()),
        Cell::Bytes { .. } => Value::Bytes(cell.as_bytes().unwrap_or_default()),
    }
}

/// What a cell is as a field of a record.
fn document_of(cell: &Cell) -> Result<Document, StoreError> {
    Ok(match cell {
        Cell::Null => Document::null(),
        Cell::Bool { value } => Document::from(*value),
        Cell::Int { value } => Document::from(*value),
        Cell::Real { value } => Document::try_from(*value)
            .map_err(|_| StoreError::Bad("a real number must be finite".to_owned()))?,
        Cell::Text { value } | Cell::Json { value } => Document::from(value.as_str()),
        Cell::Bytes { .. } => Document::from(cell.as_bytes().unwrap_or_default()),
    })
}

/// A record of `info` made of a row whose cells `normalize_row` has checked; a null cell is a field left out.
fn record_of(info: &TableInfo, row: &BTreeMap<String, Cell>) -> Result<Document, StoreError> {
    let row = normalize_row(info, row)?;
    let mut map = Map::new();
    for (name, cell) in &row {
        if !cell.is_null() {
            map.set(name, document_of(cell)?);
        }
    }
    Ok(map.into())
}

/// The records of one table of the catalog's description: its columns as the fields of an object, its key, its indexes and, for the
/// text of events, the words index.
fn record_table(info: &TableInfo) -> Result<Table, StoreError> {
    let mut object = SchemaBuilder::new();
    for column in &info.columns {
        let kind = match column.kind {
            ColumnType::Text | ColumnType::Json => KindBuilder::string(),
            ColumnType::Int => KindBuilder::int(),
            ColumnType::Real => KindBuilder::float(),
            ColumnType::Bool => KindBuilder::bool(),
            ColumnType::Blob => KindBuilder::bytes(),
        };
        let field = FieldBuilder::new(&column.name, kind);
        object = object.field(if column.nullable {
            field
        } else {
            field.required()
        });
    }
    let schema = object
        .finish()
        .map_err(|e| StoreError::Internal(format!("a table's columns cannot be described: {e}")))?;
    let schema = SchemaRef::new(&schema)
        .ok_or_else(|| StoreError::Internal("a table's columns are not a schema".to_owned()))?;
    let key: Vec<&str> = info.key.iter().map(String::as_str).collect();
    let mut table = Table::from_schema(&info.name, schema).key(&key);
    for index in &info.indexes {
        let columns: Vec<&str> = index.columns.iter().map(String::as_str).collect();
        table = if index.unique {
            table.unique(&index.name, &columns)
        } else {
            table.index(&columns)
        };
    }
    if info.name == SEARCH_TABLE
        && info
            .column(SEARCH_COLUMN)
            .is_some_and(|c| c.kind == ColumnType::Text)
    {
        table = table.text_index(SEARCH_COLUMN, TextSearch::Simple);
    }
    Ok(table)
}

/// What the migrations, applied in order, make of the host's tables, as the steps a store brings itself up to date by.
fn history_schema(
    version: u32,
    records: &BTreeMap<String, Table>,
    migrations: &[Migration],
) -> Result<RecordSchema, StoreError> {
    let mut builder = RecordSchema::builder(HISTORY_SCHEMA, i64::from(version));
    for table in records.values() {
        builder = builder.table(table);
    }
    // The indexes seen so far, by table, so that dropping one names the columns it was on.
    let mut known: Vec<(String, canoa::history_store::IndexInfo)> = Vec::new();
    for migration in migrations {
        let at = i64::from(migration.to_version);
        for step in &migration.steps {
            match step {
                Step::CreateTable { table } => {
                    known.extend(
                        table
                            .indexes
                            .iter()
                            .map(|i| (table.name.clone(), i.clone())),
                    );
                    builder = builder.step(at, DbStep::add_table(&table.name));
                }
                Step::AddColumn { table, column } => {
                    builder = builder.step(at, DbStep::add_column(table, &column.name));
                    if table == SEARCH_TABLE
                        && column.name == SEARCH_COLUMN
                        && column.kind == ColumnType::Text
                    {
                        builder = builder.step(at, DbStep::add_text_index(table, &column.name));
                    }
                }
                Step::CreateIndex { table, index } => {
                    known.push((table.clone(), index.clone()));
                    let columns: Vec<&str> = index.columns.iter().map(String::as_str).collect();
                    builder = builder.step(
                        at,
                        if index.unique {
                            DbStep::add_unique(table, &index.name)
                        } else {
                            DbStep::add_index(table, &columns)
                        },
                    );
                }
                Step::DropIndex { table, name } => {
                    let found = known
                        .iter()
                        .position(|(t, i)| t == table && &i.name == name)
                        .map(|at| known.remove(at).1);
                    let Some(index) = found else {
                        continue;
                    };
                    if index.unique {
                        return Err(StoreError::Bad(format!(
                            "the unique index {name} cannot be dropped"
                        )));
                    }
                    let columns: Vec<&str> = index.columns.iter().map(String::as_str).collect();
                    builder = builder.step(at, DbStep::drop_index(table, &columns));
                }
            }
        }
    }
    builder.build().map_err(|e| input_error(&e, 0))
}

/// What a migration must hold for a table, column or index to be made from it.
fn check_migration(migration: &Migration) -> Result<(), StoreError> {
    let bad = |what: String| Err(StoreError::Bad(what));
    if migration.to_version == 0 {
        return bad("a migration goes to a version of at least one".to_owned());
    }
    for step in &migration.steps {
        match step {
            Step::CreateTable { table } => {
                if !is_ident(&table.name)
                    || table.name.starts_with("sqlite_")
                    || table.name == HELD
                    || table.name == CATALOG
                    || table.columns.iter().any(|c| !is_ident(&c.name))
                {
                    return bad(format!(
                        "{:?} is not a name a table or column may have",
                        table.name
                    ));
                }
                if table.key.is_empty() || table.key.iter().any(|k| table.column(k).is_none()) {
                    return bad(format!("the key of {} names a column it lacks", table.name));
                }
                for index in &table.indexes {
                    check_index(&index.name, &index.columns)?;
                }
            }
            Step::AddColumn { column, .. } => {
                if !is_ident(&column.name) {
                    return bad(format!("{:?} is not a name a column may have", column.name));
                }
            }
            Step::CreateIndex { index, .. } => check_index(&index.name, &index.columns)?,
            Step::DropIndex { .. } => {}
        }
    }
    Ok(())
}

fn check_index(name: &str, columns: &[String]) -> Result<(), StoreError> {
    if is_ident(name) && !columns.is_empty() {
        Ok(())
    } else {
        Err(StoreError::Bad(format!(
            "{name:?} is not a name an index may have"
        )))
    }
}

/// The rows a condition keeps, as coqui-db reads them.
fn cond_of(cond: &canoa::history_store::Cond) -> Filter {
    let column = cond.column.as_str();
    let first = cond.values.first();
    let text = first.and_then(Cell::as_text);
    let none = || Filter::in_list(column, Vec::<Value>::new());
    match (cond.op, first, text) {
        (Op::Eq, Some(cell), _) => Filter::eq(column, value_of(cell)),
        (Op::Ne, Some(cell), _) => Filter::ne(column, value_of(cell)),
        (Op::Lt, Some(cell), _) => Filter::lt(column, value_of(cell)),
        (Op::Le, Some(cell), _) => Filter::le(column, value_of(cell)),
        (Op::Gt, Some(cell), _) => Filter::gt(column, value_of(cell)),
        (Op::Ge, Some(cell), _) => Filter::ge(column, value_of(cell)),
        (Op::In, ..) => Filter::in_list(column, cond.values.iter().map(value_of)),
        (Op::IsNull, ..) => Filter::is_null(column),
        (Op::NotNull, ..) => Filter::not_null(column),
        (Op::Prefix, _, Some(text)) => Filter::prefix(column, text),
        (Op::Contains, _, Some(text)) => Filter::contains(column, text),
        (Op::Suffix, _, Some(text)) => Filter::suffix(column, text),
        (Op::Matches, _, Some(text)) => {
            // Only the text of events is indexed; a question of no word, or of another column, keeps no row.
            Words::all(text)
                .ok()
                .filter(|_| column == SEARCH_COLUMN)
                .map_or_else(none, |words| Filter::matches(column, words))
        }
        _ => none(),
    }
}

/// The rows a filter of the kind keeps, as coqui-db reads them; `None` for every row. The filter is checked against `info` first.
pub(crate) fn filter_of(
    info: &TableInfo,
    filter: &KindFilter,
) -> Result<Option<Filter>, StoreError> {
    check_filter(info, filter)?;
    if filter.iter().any(Vec::is_empty) {
        return Ok(None);
    }
    let mut any: Option<Filter> = None;
    for alternative in filter {
        let mut all: Option<Filter> = None;
        for cond in alternative {
            let one = if cond.op == Op::Matches && info.name != SEARCH_TABLE {
                Filter::in_list(cond.column.as_str(), Vec::<Value>::new())
            } else {
                cond_of(cond)
            };
            all = Some(match all {
                None => one,
                Some(rest) => rest.and(one),
            });
        }
        if let Some(all) = all {
            any = Some(match any {
                None => all,
                Some(rest) => rest.or(all),
            });
        }
    }
    Ok(any)
}

/// One change of a write, checked and turned into what coqui-db runs.
enum Prepared {
    Insert(String, Document),
    Upsert(String, Document),
    Update(String, Option<Filter>, Vec<(String, Expr)>),
    Delete(String, Option<Filter>),
}

fn prepare_update(tables: &[TableInfo], update: &Update) -> Result<Prepared, StoreError> {
    let info = find_info(tables, &update.table)?;
    let filter = filter_of(info, &update.filter)?;
    let mut set: Vec<(String, Expr)> = Vec::new();
    for (name, cell) in &update.set {
        let cell = normalize_cell(info, name, cell)?;
        let expr = if cell.is_null() {
            Expr::null()
        } else {
            Expr::value(value_of(&cell))
        };
        set.push((name.clone(), expr));
    }
    for (name, by) in &update.add {
        if !info.column(name).is_some_and(|c| c.kind == ColumnType::Int) {
            return Err(StoreError::Bad(format!(
                "{name} is not an integer column of {}",
                info.name
            )));
        }
        set.push((
            name.clone(),
            Expr::column(name)
                .coalesce(Expr::value(0))
                .add(Expr::value(*by)),
        ));
    }
    if set.is_empty() {
        return Err(StoreError::Bad("an update changes no column".to_owned()));
    }
    Ok(Prepared::Update(update.table.clone(), filter, set))
}

fn prepare(tables: &[TableInfo], change: &Change) -> Result<Prepared, StoreError> {
    match change {
        Change::Insert { table, row } => Ok(Prepared::Insert(
            table.clone(),
            record_of(find_info(tables, table)?, row)?,
        )),
        Change::Upsert { table, row } => Ok(Prepared::Upsert(
            table.clone(),
            record_of(find_info(tables, table)?, row)?,
        )),
        Change::Update { update } => prepare_update(tables, update),
        Change::Delete { table, filter } => Ok(Prepared::Delete(
            table.clone(),
            filter_of(find_info(tables, table)?, filter)?,
        )),
    }
}

pub(crate) fn find_info<'a>(
    tables: &'a [TableInfo],
    name: &str,
) -> Result<&'a TableInfo, StoreError> {
    tables
        .iter()
        .find(|table| table.name == name)
        .ok_or_else(|| StoreError::Bad(format!("there is no table {name}")))
}

/// The bytes the database takes: the file and its log.
fn size_of(path: &Path) -> u64 {
    let main = std::fs::metadata(path).map_or(0, |m| m.len());
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    main + std::fs::metadata(log).map_or(0, |m| m.len())
}

impl SqliteDb {
    /// Opens the database `options` describe.
    ///
    /// # Errors
    ///
    /// The file cannot be opened, is not a database, or has no schema when `create` is false.
    pub fn open(options: &Options) -> Result<Self, StoreError> {
        let busy_ms = options.busy_timeout_ms;
        let fail = |e: &coqui_db::Error| store_error(e, busy_ms);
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
        if exists {
            refuse_earlier_file(&options.path, busy_ms)?;
        }
        if !exists {
            make_private(&options.path)?;
        }
        let mut builder = Database::builder(Location::file(&options.path))
            .busy_timeout(Duration::from_millis(busy_ms))
            .read_only(options.read_only);
        if !options.read_only {
            if options.journal == Journal::Delete {
                builder = builder.sqlite_pragma("journal_mode", "DELETE");
            }
            builder = builder.sqlite_pragma(
                "synchronous",
                match options.synchronous {
                    Synchronous::Off => "OFF",
                    Synchronous::Normal => "NORMAL",
                    Synchronous::Full => "FULL",
                },
            );
        }
        let database = builder.open().map_err(|e| fail(&e))?;
        if !options.create {
            let held = database
                .read_one(
                    "SELECT name FROM sqlite_master WHERE type = 'table' AND name = $1",
                    &[Value::from(CATALOG)],
                )
                .map_err(|e| fail(&e))?;
            if held.is_empty() {
                return Err(StoreError::Corrupt(
                    "the database holds no schema".to_owned(),
                ));
            }
        }
        let catalog: Table<Migration> = Table::new::<Migration>(CATALOG).key(&["to_version"]);
        let schema = RecordSchema::builder(CATALOG_SCHEMA, 1)
            .table(&catalog)
            .build()
            .map_err(|e| fail(&e))?;
        let store = Store::with_database(database, &schema).map_err(|e| fail(&e))?;
        let db = Self {
            inner: Mutex::new(Some(Inner {
                store,
                catalog,
                loaded: None,
            })),
            path: options.path.clone(),
            read_only: options.read_only,
            busy_ms,
            reply_bytes: options.reply_bytes.max(1),
        };
        let version = db.with(|inner| Ok(db.loaded(inner)?.version))?;
        if version == 0 && !options.create {
            return Err(StoreError::Corrupt(
                "the database holds no schema".to_owned(),
            ));
        }
        Ok(db)
    }

    pub(crate) fn with<T>(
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

    /// The tables the catalog describes now, read again when another connection added a migration.
    pub(crate) fn loaded(&self, inner: &mut Inner) -> Result<Arc<Loaded>, StoreError> {
        let fail = |e: &coqui_db::Error| store_error(e, self.busy_ms);
        let counter = inner
            .store
            .read(|tx| tx.counter(&inner.catalog))
            .map_err(|e| fail(&e))?;
        if let Some(loaded) = &inner.loaded
            && loaded.counter == counter
        {
            return Ok(Arc::clone(loaded));
        }
        let found = inner
            .store
            .read(|tx| {
                tx.find(
                    &inner.catalog,
                    &Filter::all(),
                    &Order::asc("to_version"),
                    MIGRATIONS,
                )
            })
            .map_err(|e| fail(&e))?;
        let migrations: Vec<Migration> = found.into_iter().map(|stored| stored.row).collect();
        let mut tables = Vec::new();
        for migration in &migrations {
            apply_migration(&mut tables, migration).map_err(|e| {
                StoreError::Corrupt(format!("a recorded migration cannot be applied: {e}"))
            })?;
        }
        let version = migrations.last().map_or(0, |m| m.to_version);
        let mut records = BTreeMap::new();
        for table in &tables {
            records.insert(table.name.clone(), record_table(table)?);
        }
        if !tables.is_empty() {
            let schema = history_schema(version, &records, &migrations)?;
            inner.store.attach(&schema).map_err(|e| fail(&e))?;
        }
        let loaded = Arc::new(Loaded {
            counter,
            version,
            tables,
            records,
        });
        inner.loaded = Some(Arc::clone(&loaded));
        Ok(loaded)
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
        check_migration(migration)?;
        let current = self.loaded(inner)?;
        if migration.to_version <= current.version {
            return Err(StoreError::Conflict(format!(
                "the store is at version {}",
                current.version
            )));
        }
        let mut next = current.tables.clone();
        apply_migration(&mut next, migration)?;
        let fail = |e: &coqui_db::Error| input_error(e, self.busy_ms);
        inner
            .store
            .write(|tx| tx.insert(&inner.catalog, migration))
            .map_err(|e| fail(&e))?;
        // The row is the migration; the tables follow it, and a store that cannot make them goes back to what it was.
        let made = self.loaded(inner);
        if let Err(error) = made {
            let key = [Value::Int(i64::from(migration.to_version))];
            let _ = inner.store.write(|tx| tx.delete(&inner.catalog, &key));
            let _ = self.loaded(inner);
            return Err(error);
        }
        Ok(())
    }

    fn write_in(&self, inner: &mut Inner, write: &Write) -> Result<Written, StoreError> {
        self.writable()?;
        let loaded = self.loaded(inner)?;
        let ops = write
            .ops
            .iter()
            .map(|change| prepare(&loaded.tables, change))
            .collect::<Result<Vec<_>, _>>()?;
        let affected = inner
            .store
            .write(|tx| {
                let mut affected = 0_u64;
                for op in &ops {
                    affected += match op {
                        Prepared::Insert(table, record) => {
                            tx.insert(&loaded.records[table], record)?;
                            1
                        }
                        Prepared::Upsert(table, record) => {
                            tx.put(&loaded.records[table], record)?;
                            1
                        }
                        Prepared::Update(table, filter, set) => {
                            let set: Vec<(&str, Expr)> =
                                set.iter().map(|(n, e)| (n.as_str(), e.clone())).collect();
                            tx.update_where(
                                &loaded.records[table],
                                &filter.clone().unwrap_or_else(Filter::all),
                                &set,
                            )?
                        }
                        Prepared::Delete(table, Some(filter)) => {
                            tx.delete_where(&loaded.records[table], filter)?
                        }
                        Prepared::Delete(table, None) => tx.delete_all(&loaded.records[table])?,
                    };
                }
                Ok::<_, coqui_db::Error>(affected)
            })
            .map_err(|e| input_error(&e, self.busy_ms))?;
        Ok(Written { affected })
    }
}

/// Refuses a file an earlier build made, which kept its tables' descriptions in a table of its own and which this build does not
/// read; the file is opened read-only, so it is left as it was.
fn refuse_earlier_file(path: &Path, busy_ms: u64) -> Result<(), StoreError> {
    let Ok(database) = Database::builder(Location::file(path))
        .busy_timeout(Duration::from_millis(busy_ms))
        .read_only(true)
        .open()
    else {
        // Not a database, or not readable: the open that follows says what it is.
        return Ok(());
    };
    let held = database
        .read_one(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = $1",
            &[Value::from(HELD)],
        )
        .unwrap_or_default();
    if held.is_empty() {
        return Ok(());
    }
    Err(StoreError::Corrupt(format!(
        "{} is a conversation file from an earlier version of Canoa, which this version does not read; it was left as it was. \
         Choose another file, or delete this one to start over",
        path.display()
    )))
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
            let loaded = self.loaded(inner)?;
            Ok(SchemaState {
                version: loaded.version,
                tables: loaded.tables.clone(),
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
            let loaded = self.loaded(inner)?;
            let (info, table) = loaded.find(&select.table)?;
            let filter = filter_of(info, &select.filter)?.unwrap_or_else(Filter::all);
            inner
                .store
                .read(|tx| tx.count(table, &filter))
                .map_err(|e| input_error(&e, self.busy_ms))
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
            let loaded = self.loaded(inner)?;
            let mut tables: Vec<&dyn AnyTable> = vec![&inner.catalog];
            tables.extend(loaded.records.values().map(|t| t as &dyn AnyTable));
            let counter = inner
                .store
                .read(|tx| tx.counter_of(&tables))
                .map_err(|e| store_error(&e, self.busy_ms))?;
            Ok(counter.to_string())
        })
    }

    fn stats(&self) -> Result<Stats, ProviderError> {
        self.with(|inner| {
            let loaded = self.loaded(inner)?;
            let rows = inner
                .store
                .read(|tx| {
                    let mut rows = BTreeMap::new();
                    for (name, table) in &loaded.records {
                        rows.insert(name.clone(), tx.count(table, &Filter::all())?);
                    }
                    Ok::<_, coqui_db::Error>(rows)
                })
                .map_err(|e| store_error(&e, self.busy_ms))?;
            Ok(Stats {
                bytes: Some(size_of(&self.path)),
                rows,
            })
        })
    }

    fn compact(&self) -> Result<Compacted, ProviderError> {
        self.with(|inner| {
            self.writable()?;
            let database = inner
                .store
                .database()
                .ok_or_else(|| StoreError::Gone("the database is closed".to_owned()))?;
            let before = size_of(&self.path);
            database
                .compact()
                .map_err(|e| store_error(&e, self.busy_ms))?;
            Ok(Compacted {
                before,
                after: size_of(&self.path),
            })
        })
    }

    fn release(&self) -> Result<(), ProviderError> {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = None;
        Ok(())
    }
}
