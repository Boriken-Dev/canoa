//! What a SQL provider of the `history_store` kind shares: the statements the structured calls compile to, in a dialect's words, and
//! [`SqlDb`], a store over any engine that can run one statement at a time ([`Wire`]).
//!
//! A provider that is a database writes a [`Dialect`] (how a parameter, a type and a text test are spelled) and a [`Wire`] (how one
//! statement runs on its client, and how a transaction begins and ends), and gets `select`, `count`, `aggregate`, `write`, `migrate`
//! and `schema` from here. A value is never spliced into statement text: [`Statement::params`] carries it. A provider that needs more
//! than the generic engine gives (SQLite's full-text index, its second read-only connection) compiles with the same functions and runs
//! the statements itself, as `canoa-sqlite` does.
//!
//! [`PostgresDialect`] is the dialect of the next provider, written down and tested before that provider exists, so the seam is known to
//! carry what PostgreSQL needs: numbered parameters, `bigint`, `jsonb`, `bytea`, a tsvector search.

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use std::sync::{Mutex, PoisonError};

use coqui_acp_api::guatiao::library::ProviderError;
use serde_json::{Value, json};

use super::{
    AggFn, Aggregate, Cell, Change, ColumnInfo, ColumnType, Compacted, Cond, Filter, HistoryDb,
    IndexInfo, Migration, Op, Plan, Rows, SchemaState, Select, Sql, Stats, Step, StoreError,
    TableInfo, Update, Write, Written, check_filter, next_cursor, normalize_cell, normalize_row,
    plan_select, search_words,
};

/// The table that holds each table's description.
pub const TABLES: &str = "canoa_tables";
/// The table that holds the schema version and the revision.
pub const META: &str = "canoa_meta";

/// The words one engine speaks.
pub trait Dialect: Send + Sync {
    /// The dialect's name, as a provider's description says it (`sqlite`, `postgres`).
    fn name(&self) -> &'static str;

    /// The spelling of the parameter at `position`, counted from 1.
    fn param(&self, position: usize) -> String;

    /// The type a column of `kind` has.
    fn column_type(&self, kind: ColumnType) -> &'static str;

    /// How an identifier is quoted.
    fn quote(&self, name: &str) -> String {
        format!("\"{name}\"")
    }

    /// A test that `column` starts with, holds or ends with the literal `needle` (`op` is `Prefix`, `Contains` or `Suffix`); no
    /// character of the needle is a wildcard.
    fn text_test(&self, op: Op, column: &str, needle: &str, params: &mut Params) -> String;

    /// A test that `column` of `table` holds every one of `words`, whole, with the case ignored; `None` when the engine has no
    /// full-text search (the condition then matches nothing).
    fn matches(
        &self,
        table: &str,
        column: &str,
        words: &[String],
        params: &mut Params,
    ) -> Option<String>;
}

/// The parameters of a statement, in the order its text names them.
#[derive(Debug, Default, Clone)]
pub struct Params(pub Vec<Cell>);

impl Params {
    /// Adds `cell` and answers the text that names it in `dialect`.
    pub fn add(&mut self, dialect: &dyn Dialect, cell: Cell) -> String {
        self.0.push(cell);
        dialect.param(self.0.len())
    }
}

/// One statement and what it binds.
#[derive(Debug, Clone, PartialEq)]
pub struct Statement {
    /// The text, with the dialect's parameters.
    pub text: String,
    /// The values, in order.
    pub params: Vec<Cell>,
}

fn bad<T>(why: String) -> Result<T, StoreError> {
    Err(StoreError::Bad(why))
}

/// Whether `name` is one a table or column may have: lower-case letters, digits and `_`, at most 64.
#[must_use]
pub fn is_ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The table `name` of `tables`.
///
/// # Errors
///
/// There is none.
pub fn find<'a>(tables: &'a [TableInfo], name: &str) -> Result<&'a TableInfo, StoreError> {
    tables
        .iter()
        .find(|table| table.name == name)
        .ok_or_else(|| StoreError::Bad(format!("there is no table {name}")))
}

fn condition(d: &dyn Dialect, table: &str, cond: &Cond, params: &mut Params) -> String {
    let column = d.quote(&cond.column);
    let one = || cond.values.first().cloned().unwrap_or(Cell::Null);
    let needle = || {
        cond.values
            .first()
            .and_then(Cell::as_text)
            .unwrap_or("")
            .to_owned()
    };
    match cond.op {
        Op::IsNull => format!("{column} IS NULL"),
        Op::NotNull => format!("{column} IS NOT NULL"),
        Op::In if cond.values.is_empty() => "1 = 0".to_owned(),
        Op::In => {
            let marks: Vec<String> = cond
                .values
                .iter()
                .map(|value| params.add(d, value.clone()))
                .collect();
            format!("{column} IN ({})", marks.join(", "))
        }
        Op::Matches => {
            let words = search_words(&needle());
            if words.is_empty() {
                return "1 = 0".to_owned();
            }
            d.matches(table, &cond.column, &words, params)
                .unwrap_or_else(|| "1 = 0".to_owned())
        }
        Op::Prefix | Op::Contains | Op::Suffix => d.text_test(cond.op, &column, &needle(), params),
        op => {
            let mark = params.add(d, one());
            let sign = match op {
                Op::Eq => "=",
                Op::Ne => "<>",
                Op::Lt => "<",
                Op::Le => "<=",
                Op::Gt => ">",
                _ => ">=",
            };
            format!("{column} {sign} {mark}")
        }
    }
}

/// ` WHERE ...` for `filter` over `table`, or nothing when the filter keeps every row; the values go to `params`.
pub fn where_clause(d: &dyn Dialect, table: &str, filter: &Filter, params: &mut Params) -> String {
    if filter.is_empty() {
        return String::new();
    }
    let alternatives: Vec<String> = filter
        .iter()
        .map(|alternative| {
            if alternative.is_empty() {
                "1 = 1".to_owned()
            } else {
                let conds: Vec<String> = alternative
                    .iter()
                    .map(|cond| condition(d, table, cond, params))
                    .collect();
                format!("({})", conds.join(" AND "))
            }
        })
        .collect();
    format!(" WHERE {}", alternatives.join(" OR "))
}

/// A select, compiled: the statement, the columns it fetches (the answer's columns, then the order's the answer left out) and the
/// type each is read as.
#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    /// The statement; it asks for one row more than the plan's limit, to know whether there is a next page.
    pub statement: Statement,
    /// The columns, in the order the statement selects them.
    pub fetched: Vec<String>,
    /// How each is read.
    pub kinds: Vec<Option<ColumnType>>,
}

/// The statement a checked select is.
#[must_use]
pub fn select_statement(d: &dyn Dialect, info: &TableInfo, plan: &Plan) -> Compiled {
    let mut fetched = plan.columns.clone();
    for by in &plan.order {
        if !fetched.contains(&by.column) {
            fetched.push(by.column.clone());
        }
    }
    let mut params = Params::default();
    let filter = where_clause(d, &info.name, &plan.filter, &mut params);
    let order: Vec<String> = plan
        .order
        .iter()
        .map(|o| {
            format!(
                "{}{}",
                d.quote(&o.column),
                if o.desc { " DESC" } else { "" }
            )
        })
        .collect();
    let columns: Vec<String> = fetched.iter().map(|c| d.quote(c)).collect();
    let text = format!(
        "SELECT {} FROM {}{filter} ORDER BY {} LIMIT {}",
        columns.join(", "),
        d.quote(&info.name),
        order.join(", "),
        plan.limit + 1
    );
    let kinds = fetched
        .iter()
        .map(|name| info.column(name).map(|c| c.kind))
        .collect();
    Compiled {
        statement: Statement {
            text,
            params: params.0,
        },
        fetched,
        kinds,
    }
}

/// The statement an aggregate is, with the type each answered column is read as.
///
/// # Errors
///
/// An unknown column, a sum of a column that is not a number, or a figure that needs a column and names none.
pub fn aggregate_statement(
    d: &dyn Dialect,
    info: &TableInfo,
    aggregate: &Aggregate,
) -> Result<(Statement, Vec<Option<ColumnType>>), StoreError> {
    check_filter(info, &aggregate.filter)?;
    for name in aggregate
        .group_by
        .iter()
        .chain(aggregate.figures.iter().filter_map(|f| f.column.as_ref()))
    {
        if info.column(name).is_none() {
            return bad(format!("the table {} has no column {name}", info.name));
        }
    }
    let mut select: Vec<String> = aggregate.group_by.iter().map(|c| d.quote(c)).collect();
    let mut kinds: Vec<Option<ColumnType>> = aggregate
        .group_by
        .iter()
        .map(|c| info.column(c).map(|c| c.kind))
        .collect();
    for figure in &aggregate.figures {
        let column = figure.column.as_deref();
        let kind = column.and_then(|c| info.column(c)).map(|c| c.kind);
        let (call, out) = match (figure.func, column) {
            (AggFn::Count, None) => ("COUNT(*)".to_owned(), Some(ColumnType::Int)),
            (AggFn::Count, Some(c)) => (format!("COUNT({})", d.quote(c)), Some(ColumnType::Int)),
            (_, None) => return bad(format!("{} needs a column", figure.name)),
            (AggFn::Sum, Some(c)) => {
                if !matches!(kind, Some(ColumnType::Int | ColumnType::Real)) {
                    return bad(format!(
                        "{} sums a column that is not a number",
                        figure.name
                    ));
                }
                (format!("SUM({})", d.quote(c)), kind)
            }
            (AggFn::Min, Some(c)) => (format!("MIN({})", d.quote(c)), kind),
            (AggFn::Max, Some(c)) => (format!("MAX({})", d.quote(c)), kind),
        };
        select.push(call);
        kinds.push(out);
    }
    let mut params = Params::default();
    let filter = where_clause(d, &info.name, &aggregate.filter, &mut params);
    let group = if aggregate.group_by.is_empty() {
        String::new()
    } else {
        let by: Vec<String> = aggregate.group_by.iter().map(|c| d.quote(c)).collect();
        format!(" GROUP BY {0} ORDER BY {0}", by.join(", "))
    };
    let text = format!(
        "SELECT {} FROM {}{filter}{group}",
        select.join(", "),
        d.quote(&info.name)
    );
    Ok((
        Statement {
            text,
            params: params.0,
        },
        kinds,
    ))
}

fn update_statement(
    d: &dyn Dialect,
    tables: &[TableInfo],
    update: &Update,
) -> Result<Statement, StoreError> {
    let info = find(tables, &update.table)?;
    check_filter(info, &update.filter)?;
    let mut sets = Vec::new();
    let mut params = Params::default();
    for (name, cell) in &update.set {
        let cell = normalize_cell(info, name, cell)?;
        let mark = params.add(d, cell);
        sets.push(format!("{} = {mark}", d.quote(name)));
    }
    for (name, by) in &update.add {
        if !info.column(name).is_some_and(|c| c.kind == ColumnType::Int) {
            return bad(format!("{name} is not an integer column of {}", info.name));
        }
        let mark = params.add(d, Cell::int(*by));
        let quoted = d.quote(name);
        sets.push(format!("{quoted} = COALESCE({quoted}, 0) + {mark}"));
    }
    if sets.is_empty() {
        return bad("an update changes no column".to_owned());
    }
    let clause = where_clause(d, &info.name, &update.filter, &mut params);
    Ok(Statement {
        text: format!(
            "UPDATE {} SET {}{clause}",
            d.quote(&update.table),
            sets.join(", ")
        ),
        params: params.0,
    })
}

/// The statement one change of a write is.
///
/// # Errors
///
/// An unknown table or column, a value of the wrong type, or an update that changes nothing.
pub fn change_statement(
    d: &dyn Dialect,
    tables: &[TableInfo],
    change: &Change,
) -> Result<Statement, StoreError> {
    match change {
        Change::Insert { table, row } | Change::Upsert { table, row } => {
            let info = find(tables, table)?;
            let row = normalize_row(info, row)?;
            let names: Vec<String> = info.columns.iter().map(|c| d.quote(&c.name)).collect();
            let mut params = Params::default();
            let marks: Vec<String> = info
                .columns
                .iter()
                .map(|c| params.add(d, row.get(&c.name).cloned().unwrap_or(Cell::Null)))
                .collect();
            let mut text = format!(
                "INSERT INTO {} ({}) VALUES ({})",
                d.quote(table),
                names.join(", "),
                marks.join(", ")
            );
            if matches!(change, Change::Upsert { .. }) {
                let key: Vec<String> = info.key.iter().map(|k| d.quote(k)).collect();
                let sets: Vec<String> = info
                    .columns
                    .iter()
                    .filter(|c| !info.key.contains(&c.name))
                    .map(|c| format!("{0} = excluded.{0}", d.quote(&c.name)))
                    .collect();
                if sets.is_empty() {
                    text.push_str(&format!(" ON CONFLICT ({}) DO NOTHING", key.join(", ")));
                } else {
                    text.push_str(&format!(
                        " ON CONFLICT ({}) DO UPDATE SET {}",
                        key.join(", "),
                        sets.join(", ")
                    ));
                }
            }
            Ok(Statement {
                text,
                params: params.0,
            })
        }
        Change::Update { update } => update_statement(d, tables, update),
        Change::Delete { table, filter } => {
            let info = find(tables, table)?;
            check_filter(info, filter)?;
            let mut params = Params::default();
            let clause = where_clause(d, table, filter, &mut params);
            Ok(Statement {
                text: format!("DELETE FROM {}{clause}", d.quote(table)),
                params: params.0,
            })
        }
    }
}

fn index_statement(
    d: &dyn Dialect,
    table: &TableInfo,
    index: &IndexInfo,
) -> Result<Statement, StoreError> {
    if !is_ident(&index.name) || index.columns.is_empty() {
        return bad(format!("{:?} is not an index a table may have", index.name));
    }
    for column in &index.columns {
        if table.column(column).is_none() {
            return bad(format!(
                "the index {} names a column {} lacks",
                index.name, table.name
            ));
        }
    }
    let columns: Vec<String> = index.columns.iter().map(|c| d.quote(c)).collect();
    Ok(Statement {
        text: format!(
            "CREATE {}INDEX {} ON {} ({})",
            if index.unique { "UNIQUE " } else { "" },
            d.quote(&index.name),
            d.quote(&table.name),
            columns.join(", ")
        ),
        params: Vec::new(),
    })
}

/// The statements that make `table` and its indexes.
///
/// # Errors
///
/// A name a table or column may not have, a key that names a column the table lacks, or an index that does.
pub fn create_table_statements(
    d: &dyn Dialect,
    table: &TableInfo,
) -> Result<Vec<Statement>, StoreError> {
    if !is_ident(&table.name) || table.columns.iter().any(|c| !is_ident(&c.name)) {
        return bad(format!(
            "{:?} is not a name a table or column may have",
            table.name
        ));
    }
    if table.key.is_empty() || table.key.iter().any(|k| table.column(k).is_none()) {
        return bad(format!("the key of {} names a column it lacks", table.name));
    }
    let columns: Vec<String> = table
        .columns
        .iter()
        .map(|c| {
            format!(
                "{} {}{}",
                d.quote(&c.name),
                d.column_type(c.kind),
                if c.nullable { "" } else { " NOT NULL" }
            )
        })
        .collect();
    let key: Vec<String> = table.key.iter().map(|k| d.quote(k)).collect();
    let mut all = vec![Statement {
        text: format!(
            "CREATE TABLE {} ({}, PRIMARY KEY ({}))",
            d.quote(&table.name),
            columns.join(", "),
            key.join(", ")
        ),
        params: Vec::new(),
    }];
    for index in &table.indexes {
        all.push(index_statement(d, table, index)?);
    }
    Ok(all)
}

/// A table's description as the text a provider keeps in [`TABLES`].
#[must_use]
pub fn table_json(table: &TableInfo) -> String {
    let kind = |k: ColumnType| match k {
        ColumnType::Text => "text",
        ColumnType::Int => "int",
        ColumnType::Real => "real",
        ColumnType::Bool => "bool",
        ColumnType::Blob => "blob",
        ColumnType::Json => "json",
    };
    json!({
        "name": table.name,
        "columns": table.columns.iter().map(|c| json!({"name": c.name, "kind": kind(c.kind), "nullable": c.nullable})).collect::<Vec<_>>(),
        "key": table.key,
        "indexes": table.indexes.iter().map(|i| json!({"name": i.name, "columns": i.columns, "unique": i.unique})).collect::<Vec<_>>(),
        "requires": table.requires,
    })
    .to_string()
}

/// The table [`table_json`] wrote.
#[must_use]
pub fn table_of(text: &str) -> Option<TableInfo> {
    let json: Value = serde_json::from_str(text).ok()?;
    let strings = |value: &Value| -> Option<Vec<String>> {
        value
            .as_array()?
            .iter()
            .map(|s| s.as_str().map(ToOwned::to_owned))
            .collect()
    };
    let columns = json["columns"]
        .as_array()?
        .iter()
        .map(|c| {
            let kind = match c["kind"].as_str()? {
                "text" => ColumnType::Text,
                "int" => ColumnType::Int,
                "real" => ColumnType::Real,
                "bool" => ColumnType::Bool,
                "blob" => ColumnType::Blob,
                "json" => ColumnType::Json,
                _ => return None,
            };
            Some(ColumnInfo {
                name: c["name"].as_str()?.to_owned(),
                kind,
                nullable: c["nullable"].as_bool()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let indexes = json["indexes"]
        .as_array()?
        .iter()
        .map(|i| {
            Some(IndexInfo {
                name: i["name"].as_str()?.to_owned(),
                columns: strings(&i["columns"])?,
                unique: i["unique"].as_bool()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(TableInfo {
        name: json["name"].as_str()?.to_owned(),
        columns,
        key: strings(&json["key"])?,
        indexes,
        requires: strings(&json["requires"])?,
    })
}

/// PostgreSQL's words.
#[derive(Debug, Default, Clone, Copy)]
pub struct PostgresDialect;

impl Dialect for PostgresDialect {
    fn name(&self) -> &'static str {
        "postgres"
    }

    fn param(&self, position: usize) -> String {
        format!("${position}")
    }

    fn column_type(&self, kind: ColumnType) -> &'static str {
        match kind {
            ColumnType::Text => "text",
            ColumnType::Int => "bigint",
            ColumnType::Real => "double precision",
            ColumnType::Bool => "boolean",
            ColumnType::Blob => "bytea",
            ColumnType::Json => "jsonb",
        }
    }

    fn text_test(&self, op: Op, column: &str, needle: &str, params: &mut Params) -> String {
        // A json column is tested as its text.
        let mark = params.add(self, Cell::text(needle));
        match op {
            Op::Prefix => format!("starts_with({column}::text, {mark})"),
            Op::Suffix => format!("right({column}::text, length({mark})) = {mark}"),
            _ => format!("position({mark} in {column}::text) > 0"),
        }
    }

    fn matches(
        &self,
        _table: &str,
        column: &str,
        words: &[String],
        params: &mut Params,
    ) -> Option<String> {
        let query = words.join(" & ");
        let mark = params.add(self, Cell::text(query));
        Some(format!(
            "to_tsvector('simple', {}) @@ to_tsquery('simple', {mark})",
            self.quote(column)
        ))
    }
}

/// One engine's way of running a statement, which [`SqlDb`] needs and nothing else of the engine.
///
/// A statement that fails is mapped to the [`StoreError`] that says why: a duplicate key is [`StoreError::Conflict`], a lock another
/// writer holds [`StoreError::Busy`], a connection that is gone [`StoreError::Gone`].
pub trait Wire: Send {
    /// Whether the table `name` exists.
    fn has_table(&mut self, name: &str) -> Result<bool, StoreError>;

    /// Runs a statement that answers rows, each cell read as the type of its column (`None`: as the engine says).
    fn query(
        &mut self,
        statement: &Statement,
        kinds: &[Option<ColumnType>],
    ) -> Result<Vec<Vec<Cell>>, StoreError>;

    /// Runs a statement that changes rows or the schema and says how many rows it changed.
    fn execute(&mut self, statement: &Statement) -> Result<u64, StoreError>;

    /// Starts a transaction.
    fn begin(&mut self) -> Result<(), StoreError>;

    /// Ends the transaction, keeping what it did.
    fn commit(&mut self) -> Result<(), StoreError>;

    /// Ends the transaction, keeping nothing.
    fn rollback(&mut self) -> Result<(), StoreError>;

    /// Runs one read-only statement of the engine's own dialect, with its columns' names.
    fn read_only(&mut self, sql: &Sql) -> Result<(Vec<String>, Vec<Vec<Cell>>), StoreError>;

    /// How many bytes the store takes, when the engine says.
    fn size(&mut self) -> Result<Option<u64>, StoreError>;
}

struct Held<W> {
    wire: W,
    tables: Option<Arc<Vec<TableInfo>>>,
}

/// A store over a [`Wire`], in a [`Dialect`].
pub struct SqlDb<W: Wire> {
    dialect: Box<dyn Dialect>,
    read_only: bool,
    reply_bytes: usize,
    sql: bool,
    held: Mutex<Held<W>>,
}

impl<W: Wire> core::fmt::Debug for SqlDb<W> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SqlDb")
            .field("dialect", &self.dialect.name())
            .finish_non_exhaustive()
    }
}

fn text_of(cell: Option<&Cell>) -> Option<&str> {
    cell.and_then(Cell::as_text)
}

impl<W: Wire> SqlDb<W> {
    /// A store over `wire` in `dialect`; `read_only` refuses every change, `reply_bytes` bounds a page of rows, and `sql` says whether
    /// the engine's own statements may be run (the capability the provider describes).
    #[must_use]
    pub fn new(
        wire: W,
        dialect: impl Dialect + 'static,
        read_only: bool,
        reply_bytes: usize,
        sql: bool,
    ) -> Self {
        Self {
            dialect: Box::new(dialect),
            read_only,
            reply_bytes,
            sql,
            held: Mutex::new(Held { wire, tables: None }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Held<W>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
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

    fn meta(&self, held: &mut Held<W>, key: &str) -> Result<Option<String>, StoreError> {
        if !held.wire.has_table(META)? {
            return Ok(None);
        }
        let rows = held.wire.query(
            &self.meta_statement(
                &format!("SELECT \"value\" FROM \"{META}\" WHERE \"key\" = $1"),
                vec![Cell::text(key)],
            ),
            &[None],
        )?;
        Ok(rows
            .first()
            .and_then(|row| text_of(row.first()))
            .map(ToOwned::to_owned))
    }

    fn tables(held: &mut Held<W>) -> Result<Arc<Vec<TableInfo>>, StoreError> {
        if let Some(tables) = &held.tables {
            return Ok(Arc::clone(tables));
        }
        let mut found = Vec::new();
        if held.wire.has_table(TABLES)? {
            let rows = held.wire.query(
                &Statement {
                    text: format!("SELECT \"info\" FROM \"{TABLES}\" ORDER BY \"name\""),
                    params: Vec::new(),
                },
                &[None],
            )?;
            for row in rows {
                let text = text_of(row.first()).unwrap_or("");
                found.push(table_of(text).ok_or_else(|| {
                    StoreError::Corrupt("a table's description cannot be read".to_owned())
                })?);
            }
        }
        let tables = Arc::new(found);
        held.tables = Some(Arc::clone(&tables));
        Ok(tables)
    }

    /// One statement with `$n` parameters spelled as the dialect spells them.
    fn meta_statement(&self, template: &str, cells: Vec<Cell>) -> Statement {
        let mut text = template.to_owned();
        for position in (1..=cells.len()).rev() {
            text = text.replace(&format!("${position}"), &self.dialect.param(position));
        }
        Statement {
            text,
            params: cells,
        }
    }

    fn in_transaction<T>(
        held: &mut Held<W>,
        run: impl FnOnce(&mut W) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        held.wire.begin()?;
        match run(&mut held.wire) {
            Ok(value) => {
                held.wire.commit()?;
                Ok(value)
            }
            Err(error) => {
                let _ = held.wire.rollback();
                Err(error)
            }
        }
    }

    fn bump(&self, wire: &mut W) -> Result<(), StoreError> {
        wire.execute(&self.meta_statement(
            &format!(
                "UPDATE \"{META}\" SET \"value\" = CAST(CAST(\"value\" AS BIGINT) + 1 AS TEXT) WHERE \"key\" = 'revision'"
            ),
            Vec::new(),
        ))
        .map(|_| ())
    }

    fn do_migrate(&self, migration: &Migration) -> Result<(), StoreError> {
        self.writable()?;
        let mut held = self.lock();
        let mut tables: Vec<TableInfo> = (*Self::tables(&mut held)?).clone();
        let d = &*self.dialect;
        let result = Self::in_transaction(&mut held, |wire| {
            let fresh = !wire.has_table(META)?;
            if fresh {
                for text in [
                    format!(
                        "CREATE TABLE \"{META}\" (\"key\" text PRIMARY KEY, \"value\" text NOT NULL)"
                    ),
                    format!(
                        "CREATE TABLE \"{TABLES}\" (\"name\" text PRIMARY KEY, \"info\" text NOT NULL)"
                    ),
                ] {
                    wire.execute(&Statement {
                        text,
                        params: Vec::new(),
                    })?;
                }
                for (key, value) in [("schema_version", "0"), ("revision", "0")] {
                    wire.execute(&self.meta_statement(
                        &format!("INSERT INTO \"{META}\" (\"key\", \"value\") VALUES ($1, $2)"),
                        vec![Cell::text(key), Cell::text(value)],
                    ))?;
                }
            }
            for step in &migration.steps {
                match step {
                    Step::CreateTable { table } => {
                        if tables.iter().any(|have| have.name == table.name) {
                            return Err(StoreError::Conflict(format!(
                                "the table {} exists",
                                table.name
                            )));
                        }
                        if table.name == TABLES || table.name == META {
                            return bad(format!("{:?} is not a name a table may have", table.name));
                        }
                        for statement in create_table_statements(d, table)? {
                            wire.execute(&statement)?;
                        }
                        tables.push(table.clone());
                    }
                    Step::AddColumn { table, column } => {
                        if !column.nullable || !is_ident(&column.name) {
                            return bad(format!(
                                "{:?} is not a column a table may gain",
                                column.name
                            ));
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
                        wire.execute(&Statement {
                            text: format!(
                                "ALTER TABLE {} ADD COLUMN {} {}",
                                d.quote(table),
                                d.quote(&column.name),
                                d.column_type(column.kind)
                            ),
                            params: Vec::new(),
                        })?;
                        info.columns.push(column.clone());
                    }
                    Step::CreateIndex { table, index } => {
                        let info = tables
                            .iter_mut()
                            .find(|t| &t.name == table)
                            .ok_or_else(|| StoreError::Bad(format!("there is no table {table}")))?;
                        wire.execute(&index_statement(d, info, index)?)?;
                        info.indexes.push(index.clone());
                    }
                    Step::DropIndex { table, name } => {
                        let info = tables
                            .iter_mut()
                            .find(|t| &t.name == table)
                            .ok_or_else(|| StoreError::Bad(format!("there is no table {table}")))?;
                        if !info.indexes.iter().any(|i| &i.name == name) {
                            return bad(format!("there is no index {name}"));
                        }
                        wire.execute(&Statement {
                            text: format!("DROP INDEX {}", d.quote(name)),
                            params: Vec::new(),
                        })?;
                        info.indexes.retain(|i| &i.name != name);
                    }
                }
            }
            wire.execute(&Statement {
                text: format!("DELETE FROM \"{TABLES}\""),
                params: Vec::new(),
            })?;
            for table in &tables {
                wire.execute(&self.meta_statement(
                    &format!("INSERT INTO \"{TABLES}\" (\"name\", \"info\") VALUES ($1, $2)"),
                    vec![Cell::text(&table.name), Cell::text(table_json(table))],
                ))?;
            }
            wire.execute(&self.meta_statement(
                &format!("UPDATE \"{META}\" SET \"value\" = $1 WHERE \"key\" = 'schema_version'"),
                vec![Cell::text(migration.to_version.to_string())],
            ))?;
            self.bump(wire)
        });
        held.tables = None;
        result
    }

    fn do_select(&self, select: &Select) -> Result<Rows, StoreError> {
        let mut held = self.lock();
        let tables = Self::tables(&mut held)?;
        let info = find(&tables, &select.table)?;
        let plan = plan_select(info, select)?;
        if plan.empty {
            return Ok(Rows {
                columns: plan.columns,
                ..Rows::default()
            });
        }
        let compiled = select_statement(&*self.dialect, info, &plan);
        let found = held.wire.query(&compiled.statement, &compiled.kinds)?;
        let mut out: Vec<Vec<Cell>> = Vec::new();
        let mut last: Option<Vec<Cell>> = None;
        let mut bytes = 0_usize;
        let mut more = false;
        for cells in found {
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
                compiled
                    .fetched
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

    fn do_count(&self, select: &Select) -> Result<u64, StoreError> {
        let mut held = self.lock();
        let tables = Self::tables(&mut held)?;
        let info = find(&tables, &select.table)?;
        check_filter(info, &select.filter)?;
        let (statement, _) = aggregate_statement(
            &*self.dialect,
            info,
            &Aggregate {
                table: select.table.clone(),
                filter: select.filter.clone(),
                group_by: Vec::new(),
                figures: vec![super::Figure::of(AggFn::Count, None, "n")],
            },
        )?;
        let rows = held.wire.query(&statement, &[Some(ColumnType::Int)])?;
        Ok(rows
            .first()
            .and_then(|row| row.first())
            .and_then(Cell::as_int)
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(0))
    }

    fn do_aggregate(&self, aggregate: &Aggregate) -> Result<Rows, StoreError> {
        let mut held = self.lock();
        let tables = Self::tables(&mut held)?;
        let info = find(&tables, &aggregate.table)?;
        let (statement, kinds) = aggregate_statement(&*self.dialect, info, aggregate)?;
        let rows = held.wire.query(&statement, &kinds)?;
        let mut columns = aggregate.group_by.clone();
        columns.extend(aggregate.figures.iter().map(|f| f.name.clone()));
        Ok(Rows {
            columns,
            rows,
            next: None,
        })
    }

    fn do_write(&self, write: &Write) -> Result<Written, StoreError> {
        self.writable()?;
        let mut held = self.lock();
        let tables = Self::tables(&mut held)?;
        // Every statement is made before any runs, so a change that names what the schema lacks changes nothing.
        let statements = write
            .ops
            .iter()
            .map(|change| change_statement(&*self.dialect, &tables, change))
            .collect::<Result<Vec<_>, _>>()?;
        let affected = Self::in_transaction(&mut held, |wire| {
            let mut affected = 0_u64;
            for statement in &statements {
                affected += wire.execute(statement)?;
            }
            self.bump(wire)?;
            Ok(affected)
        })?;
        Ok(Written { affected })
    }
}

impl<W: Wire> HistoryDb for SqlDb<W> {
    fn schema(&self) -> Result<SchemaState, ProviderError> {
        let mut held = self.lock();
        let tables = Self::tables(&mut held)?;
        let version = self
            .meta(&mut held, "schema_version")?
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        Ok(SchemaState {
            version,
            tables: (*tables).clone(),
        })
    }

    fn migrate(&self, migration: Migration) -> Result<(), ProviderError> {
        Ok(self.do_migrate(&migration)?)
    }

    fn select(&self, select: Select) -> Result<Rows, ProviderError> {
        Ok(self.do_select(&select)?)
    }

    fn count(&self, select: Select) -> Result<u64, ProviderError> {
        Ok(self.do_count(&select)?)
    }

    fn aggregate(&self, aggregate: Aggregate) -> Result<Rows, ProviderError> {
        Ok(self.do_aggregate(&aggregate)?)
    }

    fn write(&self, write: Write) -> Result<Written, ProviderError> {
        Ok(self.do_write(&write)?)
    }

    fn sql(&self, sql: Sql) -> Result<Rows, ProviderError> {
        if !self.sql {
            return Err(StoreError::Unsupported("this store has no sql".to_owned()).into());
        }
        let first = sql
            .text
            .trim_start()
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if first != "select" && first != "with" {
            return Err(StoreError::Bad("only a SELECT or WITH statement runs".to_owned()).into());
        }
        let mut held = self.lock();
        let (columns, rows) = held.wire.read_only(&sql)?;
        Ok(Rows {
            columns,
            rows,
            next: None,
        })
    }

    fn revision(&self) -> Result<String, ProviderError> {
        let mut held = self.lock();
        Ok(self
            .meta(&mut held, "revision")?
            .unwrap_or_else(|| "0".to_owned()))
    }

    fn stats(&self) -> Result<Stats, ProviderError> {
        let mut held = self.lock();
        let tables = Self::tables(&mut held)?;
        let mut rows = BTreeMap::new();
        for table in tables.iter() {
            let (statement, _) = aggregate_statement(
                &*self.dialect,
                table,
                &Aggregate {
                    table: table.name.clone(),
                    filter: Vec::new(),
                    group_by: Vec::new(),
                    figures: vec![super::Figure::of(AggFn::Count, None, "n")],
                },
            )?;
            let answer = held.wire.query(&statement, &[Some(ColumnType::Int)])?;
            let n = answer
                .first()
                .and_then(|row| row.first())
                .and_then(Cell::as_int)
                .unwrap_or(0);
            rows.insert(table.name.clone(), u64::try_from(n).unwrap_or(0));
        }
        Ok(Stats {
            bytes: held.wire.size()?,
            rows,
        })
    }

    fn compact(&self) -> Result<Compacted, ProviderError> {
        Err(StoreError::Unsupported("this store cannot be compacted".to_owned()).into())
    }

    fn release(&self) -> Result<(), ProviderError> {
        Ok(())
    }
}
