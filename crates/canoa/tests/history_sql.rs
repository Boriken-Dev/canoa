//! The seam a SQL provider is written against: the statements the structured calls compile to in PostgreSQL's words, and `SqlDb` over a
//! `Wire`. The wire here is a double that keeps only what `SqlDb` itself stores (the schema version, the revision and the tables'
//! descriptions) and records every statement and transaction event, so what a provider's client would be asked to run is checked.
#![cfg(feature = "history-store")]
#![allow(
    clippy::std_instead_of_alloc,
    clippy::std_instead_of_core,
    reason = "a test names what it uses from std"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use canoa::history_store::sql::{
    Dialect as _, Params, PostgresDialect, SqlDb, Statement, Wire, aggregate_statement,
    change_statement, create_table_statements, select_statement, where_clause,
};
use canoa::history_store::{
    AggFn, Aggregate, Cell, Change, ColumnType, Cond, Figure, HistoryDb, Op, Order, Select, Sql,
    StoreError, Update, Write, all_of, plan_select, schema,
};

fn pg() -> PostgresDialect {
    PostgresDialect
}

fn table(name: &str) -> canoa::history_store::TableInfo {
    schema::table(name).expect("a table of the schema")
}

#[test]
fn a_filter_is_numbered_parameters_in_the_order_the_text_names_them() {
    let filter = vec![
        vec![
            Cond::eq("entry", Cell::text("claude")),
            Cond::new("title", Op::Prefix, Cell::text("fix")),
            Cond::new("cwd", Op::Contains, Cell::text("src")),
        ],
        vec![
            Cond::any_of("harness", vec![Cell::text("a"), Cell::text("b")]),
            Cond::is_null("title"),
        ],
        Vec::new(),
    ];
    let mut params = Params::default();
    let text = where_clause(&pg(), "sessions", &filter, &mut params);
    assert_eq!(
        text,
        " WHERE (\"entry\" = $1 AND starts_with(\"title\"::text, $2) AND position($3 in \"cwd\"::text) > 0) OR \
         (\"harness\" IN ($4, $5) AND \"title\" IS NULL) OR 1 = 1"
    );
    assert_eq!(
        params.0,
        [
            Cell::text("claude"),
            Cell::text("fix"),
            Cell::text("src"),
            Cell::text("a"),
            Cell::text("b")
        ]
    );
    let mut params = Params::default();
    let suffix = where_clause(
        &pg(),
        "sessions",
        &all_of(vec![Cond::new("title", Op::Suffix, Cell::text("x"))]),
        &mut params,
    );
    assert_eq!(
        suffix, " WHERE (right(\"title\"::text, length($1)) = $1)",
        "a needle is bound once and used twice"
    );
    assert_eq!(params.0.len(), 1);
    let search = where_clause(
        &pg(),
        "events",
        &all_of(vec![Cond::new(
            "text",
            Op::Matches,
            Cell::text("Fix the Parser"),
        )]),
        &mut Params::default(),
    );
    assert!(search.contains("to_tsvector('simple', \"text\") @@ to_tsquery('simple', $1)"));
}

#[test]
fn a_select_after_a_cursor_is_a_keyset_filter_with_one_row_more_than_the_limit() {
    let sessions = table("sessions");
    let mut select = Select::new("sessions", 2).ordered(vec![Order::desc("updated_at")]);
    let first = plan_select(&sessions, &select).expect("a plan");
    let compiled = select_statement(&pg(), &sessions, &first);
    assert!(
        compiled
            .statement
            .text
            .ends_with("ORDER BY \"updated_at\" DESC, \"id\" LIMIT 3"),
        "{}",
        compiled.statement.text
    );
    assert!(compiled.statement.params.is_empty());
    select.after = Some(canoa::history_store::next_cursor(
        &first.order,
        &|name| match name {
            "updated_at" => Cell::int(50),
            _ => Cell::text("s9"),
        },
    ));
    let after = plan_select(&sessions, &select).expect("a plan");
    let compiled = select_statement(&pg(), &sessions, &after);
    assert!(compiled.statement.text.contains(
        "WHERE (\"updated_at\" < $1) OR (\"updated_at\" IS NULL) OR (\"updated_at\" = $2 AND \"id\" > $3)"
    ));
    assert_eq!(
        compiled.statement.params,
        [Cell::int(50), Cell::int(50), Cell::text("s9")]
    );
}

#[test]
fn a_write_is_a_statement_per_change_and_a_counter_moves_in_place() {
    let tables = vec![table("sessions")];
    let statement = |change: Change| change_statement(&pg(), &tables, &change).expect("compiled");
    let row: BTreeMap<String, Cell> = BTreeMap::from([
        ("id".to_owned(), Cell::text("s1")),
        ("entry".to_owned(), Cell::text("claude")),
        ("agent_session".to_owned(), Cell::text("a")),
        ("origin".to_owned(), Cell::text("recorded")),
        ("created_at".to_owned(), Cell::int(1)),
        ("updated_at".to_owned(), Cell::int(1)),
        ("header".to_owned(), Cell::text("{}")),
        ("turns".to_owned(), Cell::int(0)),
        ("events".to_owned(), Cell::int(0)),
        ("bytes".to_owned(), Cell::int(0)),
        ("open_turn".to_owned(), Cell::bool(false)),
    ]);
    let insert = statement(Change::Insert {
        table: "sessions".to_owned(),
        row: row.clone(),
    });
    assert!(
        insert
            .text
            .starts_with("INSERT INTO \"sessions\" (\"id\", ")
    );
    assert!(insert.text.contains("VALUES ($1, $2, $3"));
    assert!(!insert.text.contains("ON CONFLICT"));
    assert_eq!(insert.params.len(), tables[0].columns.len());
    let upsert = statement(Change::Upsert {
        table: "sessions".to_owned(),
        row,
    });
    assert!(
        upsert
            .text
            .contains("ON CONFLICT (\"id\") DO UPDATE SET \"entry\" = excluded.\"entry\"")
    );
    let update = statement(Change::Update {
        update: Update {
            table: "sessions".to_owned(),
            filter: all_of(vec![Cond::eq("id", Cell::text("s1"))]),
            set: BTreeMap::from([("title".to_owned(), Cell::text("t"))]),
            add: BTreeMap::from([("events".to_owned(), 3)]),
        },
    });
    assert_eq!(
        update.text,
        "UPDATE \"sessions\" SET \"title\" = $1, \"events\" = COALESCE(\"events\", 0) + $2 WHERE (\"id\" = $3)"
    );
    assert_eq!(
        update.params,
        [Cell::text("t"), Cell::int(3), Cell::text("s1")]
    );
    let refused = change_statement(
        &pg(),
        &tables,
        &Change::Delete {
            table: "sessions".to_owned(),
            filter: all_of(vec![Cond::eq("nowhere", Cell::int(1))]),
        },
    );
    assert!(matches!(refused, Err(StoreError::Bad(_))));
    let (figures, kinds) = aggregate_statement(
        &pg(),
        &tables[0],
        &Aggregate {
            table: "sessions".to_owned(),
            filter: Vec::new(),
            group_by: vec!["entry".to_owned()],
            figures: vec![
                Figure::of(AggFn::Count, None, "n"),
                Figure::of(AggFn::Sum, Some("bytes"), "total"),
            ],
        },
    )
    .expect("compiled");
    assert_eq!(
        figures.text,
        "SELECT \"entry\", COUNT(*), SUM(\"bytes\") FROM \"sessions\" GROUP BY \"entry\" ORDER BY \"entry\""
    );
    assert_eq!(kinds.len(), 3);
}

#[test]
fn a_table_is_made_in_postgres_types_with_its_key_and_indexes() {
    let events = table("events");
    let made = create_table_statements(&pg(), &events).expect("compiled");
    assert!(made[0].text.starts_with(
        "CREATE TABLE \"events\" (\"session_id\" text NOT NULL, \"seq\" bigint NOT NULL"
    ));
    assert!(
        made[0]
            .text
            .ends_with("PRIMARY KEY (\"session_id\", \"seq\"))")
    );
    assert!(made.len() > 1, "the indexes follow");
    assert!(
        made[1].text.starts_with("CREATE INDEX \"")
            || made[1].text.starts_with("CREATE UNIQUE INDEX \"")
    );
    let kinds = [
        (ColumnType::Json, "jsonb"),
        (ColumnType::Blob, "bytea"),
        (ColumnType::Real, "double precision"),
        (ColumnType::Bool, "boolean"),
    ];
    for (kind, name) in kinds {
        assert_eq!(pg().column_type(kind), name);
    }
}

/// What the double saw.
#[derive(Default)]
struct Seen {
    log: Vec<String>,
    /// The tables the engine holds, by the statements run.
    made: Vec<String>,
    infos: BTreeMap<String, String>,
    version: String,
    revision: i64,
    /// Fails the statement that holds this text, as a duplicate key.
    fail_on: Option<String>,
    /// Rows the next select of a table answers.
    rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Default)]
struct Double(Arc<Mutex<Seen>>);

impl Wire for Double {
    fn has_table(&mut self, name: &str) -> Result<bool, StoreError> {
        Ok(self.0.lock().unwrap().made.iter().any(|made| made == name))
    }

    fn query(
        &mut self,
        statement: &Statement,
        _kinds: &[Option<ColumnType>],
    ) -> Result<Vec<Vec<Cell>>, StoreError> {
        let mut seen = self.0.lock().unwrap();
        seen.log.push(format!("query {}", statement.text));
        if statement.text.contains("\"canoa_tables\"") {
            return Ok(seen
                .infos
                .values()
                .map(|info| vec![Cell::text(info.as_str())])
                .collect());
        }
        if statement.text.contains("\"canoa_meta\"") {
            let key = statement.params[0].as_text().unwrap_or("").to_owned();
            return Ok(vec![vec![Cell::text(if key == "revision" {
                seen.revision.to_string()
            } else {
                seen.version.clone()
            })]]);
        }
        Ok(core::mem::take(&mut seen.rows))
    }

    fn execute(&mut self, statement: &Statement) -> Result<u64, StoreError> {
        let mut seen = self.0.lock().unwrap();
        seen.log.push(format!("execute {}", statement.text));
        if seen
            .fail_on
            .as_deref()
            .is_some_and(|text| statement.text.contains(text))
        {
            return Err(StoreError::Conflict("a key exists".to_owned()));
        }
        let text = &statement.text;
        if let Some(rest) = text.strip_prefix("CREATE TABLE \"") {
            let name = rest.split('"').next().unwrap_or("").to_owned();
            seen.made.push(name);
        } else if text.starts_with("DELETE FROM \"canoa_tables\"") {
            seen.infos.clear();
        } else if text.starts_with("INSERT INTO \"canoa_tables\"") {
            let name = statement.params[0].as_text().unwrap_or("").to_owned();
            let info = statement.params[1].as_text().unwrap_or("").to_owned();
            seen.infos.insert(name, info);
        } else if text.contains("'schema_version'") {
            seen.version = statement.params[0].as_text().unwrap_or("0").to_owned();
        } else if text.contains("'revision'") {
            seen.revision += 1;
        }
        Ok(1)
    }

    fn begin(&mut self) -> Result<(), StoreError> {
        self.0.lock().unwrap().log.push("begin".to_owned());
        Ok(())
    }

    fn commit(&mut self) -> Result<(), StoreError> {
        self.0.lock().unwrap().log.push("commit".to_owned());
        Ok(())
    }

    fn rollback(&mut self) -> Result<(), StoreError> {
        self.0.lock().unwrap().log.push("rollback".to_owned());
        Ok(())
    }

    fn read_only(&mut self, sql: &Sql) -> Result<(Vec<String>, Vec<Vec<Cell>>), StoreError> {
        self.0.lock().unwrap().log.push(format!("sql {}", sql.text));
        Ok((vec!["n".to_owned()], vec![vec![Cell::int(1)]]))
    }

    fn size(&mut self) -> Result<Option<u64>, StoreError> {
        Ok(Some(4096))
    }
}

fn opened() -> (SqlDb<Double>, Double) {
    let wire = Double::default();
    let db = SqlDb::new(wire.clone(), PostgresDialect, false, 1 << 20, true);
    (db, wire)
}

#[test]
fn a_schema_is_made_in_one_transaction_and_read_back_with_its_version() {
    let (db, wire) = opened();
    assert_eq!(db.schema().expect("schema").version, 0, "an empty database");
    db.migrate(schema::v1()).expect("migrated");
    let state = db.schema().expect("schema");
    assert_eq!(state.version, schema::VERSION);
    let mut have = state.tables.clone();
    let mut wanted = schema::tables();
    have.sort_by(|a, b| a.name.cmp(&b.name));
    wanted.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(have, wanted, "a table survives as it was described");
    let seen = wire.0.lock().unwrap();
    let begin = seen
        .log
        .iter()
        .position(|line| line == "begin")
        .expect("a transaction");
    let commit = seen
        .log
        .iter()
        .position(|line| line == "commit")
        .expect("it ended");
    assert!(
        seen.log[begin..commit]
            .iter()
            .any(|line| line.starts_with("execute CREATE TABLE \"sessions\"")),
        "the tables are made inside it"
    );
    assert!(
        seen.log
            .iter()
            .any(|line| line.contains("\"started_at\" bigint"))
    );
    assert!(
        seen.log
            .iter()
            .any(|line| line.contains("\"redacted\" jsonb"))
    );
    assert_eq!(seen.revision, 1);
    drop(seen);
    assert_eq!(db.revision().expect("revision"), "1");
    let again = db.migrate(schema::v1()).expect_err("the tables exist");
    assert!(matches!(StoreError::from(again), StoreError::Conflict(_)));
}

#[test]
fn a_write_that_fails_part_way_is_rolled_back_and_one_that_cannot_compile_never_begins() {
    let (db, wire) = opened();
    db.migrate(schema::v1()).expect("migrated");
    db.schema().expect("the tables are read once");
    wire.0.lock().unwrap().log.clear();
    let favourite = |label: &str| Change::Insert {
        table: "favourites".to_owned(),
        row: BTreeMap::from([
            ("owner".to_owned(), Cell::text("o")),
            ("label".to_owned(), Cell::text(label)),
            ("model".to_owned(), Cell::text("m")),
        ]),
    };
    wire.0.lock().unwrap().fail_on = Some("INSERT INTO \"favourites\"".to_owned());
    let error = db
        .write(Write {
            ops: vec![favourite("a"), favourite("b")],
        })
        .expect_err("a duplicate");
    assert!(matches!(StoreError::from(error), StoreError::Conflict(_)));
    {
        let seen = wire.0.lock().unwrap();
        assert_eq!(seen.log.first().map(String::as_str), Some("begin"));
        assert_eq!(seen.log.last().map(String::as_str), Some("rollback"));
        assert!(!seen.log.iter().any(|line| line == "commit"));
    }
    wire.0.lock().unwrap().log.clear();
    wire.0.lock().unwrap().fail_on = None;
    let unknown = db
        .write(Write {
            ops: vec![
                favourite("a"),
                Change::Delete {
                    table: "favourites".to_owned(),
                    filter: all_of(vec![Cond::eq("nowhere", Cell::int(1))]),
                },
            ],
        })
        .expect_err("an unknown column");
    assert!(matches!(StoreError::from(unknown), StoreError::Bad(_)));
    assert!(
        wire.0.lock().unwrap().log.is_empty(),
        "nothing reached the engine: {:?}",
        wire.0.lock().unwrap().log
    );
    let written = db
        .write(Write {
            ops: vec![favourite("a"), favourite("b")],
        })
        .expect("written");
    assert_eq!(written.affected, 2);
    let seen = wire.0.lock().unwrap();
    assert_eq!(seen.log.last().map(String::as_str), Some("commit"));
    assert!(
        seen.log
            .iter()
            .any(|line| line.contains("\"canoa_meta\"") && line.contains("revision"))
    );
}

#[test]
fn a_page_of_rows_ends_at_its_limit_with_a_cursor_and_the_engine_is_asked_for_one_more() {
    let (db, wire) = opened();
    db.migrate(schema::v1()).expect("migrated");
    let row = |label: &str| vec![Cell::text("o"), Cell::text(label), Cell::text("m")];
    wire.0.lock().unwrap().rows = vec![row("a"), row("b"), row("c")];
    wire.0.lock().unwrap().log.clear();
    let rows = db.select(Select::new("favourites", 2)).expect("rows");
    assert_eq!(rows.rows.len(), 2, "the extra row only says there is more");
    assert!(rows.next.is_some());
    let seen = wire.0.lock().unwrap();
    assert!(
        seen.log
            .iter()
            .any(|line| line.starts_with("query SELECT") && line.ends_with("LIMIT 3")),
        "{:?}",
        seen.log
    );
    drop(seen);
    wire.0.lock().unwrap().rows = vec![row("a")];
    let last = db.select(Select::new("favourites", 2)).expect("rows");
    assert!(last.next.is_none());
    let refused = db
        .select(Select::new("favourites", 0))
        .expect_err("a limit");
    assert!(matches!(StoreError::from(refused), StoreError::Bad(_)));
}

#[test]
fn only_a_read_statement_runs_and_a_read_only_store_changes_nothing() {
    let (db, wire) = opened();
    db.migrate(schema::v1()).expect("migrated");
    let rows = db
        .sql(Sql {
            text: "SELECT 1 AS n".to_owned(),
            params: Vec::new(),
        })
        .expect("a select");
    assert_eq!(rows.columns, ["n"]);
    let error = db
        .sql(Sql {
            text: "DELETE FROM sessions".to_owned(),
            params: Vec::new(),
        })
        .expect_err("a delete");
    assert!(matches!(StoreError::from(error), StoreError::Bad(_)));
    let stats = db.stats().expect("stats");
    assert_eq!(stats.bytes, Some(4096));
    assert!(stats.rows.contains_key("sessions"));

    let read_only = SqlDb::new(wire.clone(), PostgresDialect, true, 1 << 20, false);
    let error = read_only.migrate(schema::v1()).expect_err("read-only");
    assert!(matches!(StoreError::from(error), StoreError::ReadOnly(_)));
    let error = read_only.write(Write::default()).expect_err("read-only");
    assert!(matches!(StoreError::from(error), StoreError::ReadOnly(_)));
    let error = read_only
        .sql(Sql {
            text: "SELECT 1".to_owned(),
            params: Vec::new(),
        })
        .expect_err("no sql");
    assert!(matches!(
        StoreError::from(error),
        StoreError::Unsupported(_)
    ));
}
