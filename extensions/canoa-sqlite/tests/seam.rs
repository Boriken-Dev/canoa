//! `canoa::history_store::sql::SqlDb` over SQLite as an engine behind a `Wire`: the seam a server database's provider is written
//! against, run through the same contract the SQLite provider passes. Nothing here is SQLite's provider: no file, no full-text index,
//! no second connection, only the statements the seam compiles and the transaction events it asks for.

use canoa::history_store::contract;
use canoa::history_store::sql::{SqlDb, Statement, Wire};
use canoa::history_store::{Cell, ColumnType, Sql, StoreError};
use canoa_sqlite::SqliteDialect;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, ErrorCode, params_from_iter};

struct Engine(Connection);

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

fn fail(error: &rusqlite::Error) -> StoreError {
    match error {
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == ErrorCode::ConstraintViolation =>
        {
            StoreError::Conflict("a key exists".to_owned())
        }
        _ => StoreError::Internal(error.to_string()),
    }
}

impl Wire for Engine {
    fn has_table(&mut self, name: &str) -> Result<bool, StoreError> {
        self.0
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?)",
                [name],
                |row| row.get(0),
            )
            .map_err(|e| fail(&e))
    }

    fn query(
        &mut self,
        statement: &Statement,
        kinds: &[Option<ColumnType>],
    ) -> Result<Vec<Vec<Cell>>, StoreError> {
        let mut stmt = self.0.prepare(&statement.text).map_err(|e| fail(&e))?;
        let values: Vec<Value> = statement.params.iter().map(value_of).collect();
        let mut rows = stmt.query(params_from_iter(values)).map_err(|e| fail(&e))?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(|e| fail(&e))? {
            out.push(
                kinds
                    .iter()
                    .enumerate()
                    .map(|(at, kind)| row.get_ref(at).map_or(Cell::Null, |v| cell_of(*kind, v)))
                    .collect(),
            );
        }
        Ok(out)
    }

    fn execute(&mut self, statement: &Statement) -> Result<u64, StoreError> {
        let values: Vec<Value> = statement.params.iter().map(value_of).collect();
        self.0
            .execute(&statement.text, params_from_iter(values))
            .map(|n| n as u64)
            .map_err(|e| fail(&e))
    }

    fn begin(&mut self) -> Result<(), StoreError> {
        self.0.execute_batch("BEGIN").map_err(|e| fail(&e))
    }

    fn commit(&mut self) -> Result<(), StoreError> {
        self.0.execute_batch("COMMIT").map_err(|e| fail(&e))
    }

    fn rollback(&mut self) -> Result<(), StoreError> {
        self.0.execute_batch("ROLLBACK").map_err(|e| fail(&e))
    }

    fn read_only(&mut self, sql: &Sql) -> Result<(Vec<String>, Vec<Vec<Cell>>), StoreError> {
        let mut stmt = self.0.prepare(&sql.text).map_err(|e| fail(&e))?;
        let columns: Vec<String> = stmt.column_names().map(ToOwned::to_owned).collect();
        let values: Vec<Value> = sql.params.iter().map(value_of).collect();
        let mut rows = stmt.query(params_from_iter(values)).map_err(|e| fail(&e))?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(|e| fail(&e))? {
            out.push(
                (0..columns.len())
                    .map(|at| row.get_ref(at).map_or(Cell::Null, |v| cell_of(None, v)))
                    .collect(),
            );
        }
        Ok((columns, out))
    }

    fn size(&mut self) -> Result<Option<u64>, StoreError> {
        Ok(None)
    }
}

fn engine() -> SqlDb<Engine> {
    let connection = Connection::open_in_memory().expect("an engine");
    SqlDb::new(
        Engine(connection),
        SqliteDialect,
        false,
        4 * 1024 * 1024,
        true,
    )
}

#[test]
fn a_store_made_by_the_seam_passes_the_contract() {
    contract::run(&engine());
}

#[test]
fn a_store_made_by_the_seam_round_trips_documents() {
    let db = engine();
    canoa::history_store::HistoryDb::migrate(&db, canoa::history_store::schema::v1())
        .expect("migrated");
    contract::run_documents(&db);
}
