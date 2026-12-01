//! SQLite's words for the statements the kind compiles to.

use canoa::history_store::sql::{Dialect, Params};
use canoa::history_store::{Cell, ColumnType, Op};

/// SQLite's dialect: `?` parameters, `INTEGER`, `TEXT`, `REAL` and `BLOB`, the text tests spelled with `instr` and `substr` (so no
/// character of a needle is a wildcard) and the full-text index of `events.text`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteDialect;

/// The table that holds the words of `events.text`.
pub(crate) const SEARCH_TABLE: &str = "events_fts";
/// The column the full-text index covers.
pub(crate) const SEARCH_COLUMN: &str = "text";

impl Dialect for SqliteDialect {
    fn name(&self) -> &'static str {
        "sqlite"
    }

    fn param(&self, _position: usize) -> String {
        "?".to_owned()
    }

    fn column_type(&self, kind: ColumnType) -> &'static str {
        match kind {
            ColumnType::Text | ColumnType::Json => "TEXT",
            ColumnType::Int | ColumnType::Bool => "INTEGER",
            ColumnType::Real => "REAL",
            ColumnType::Blob => "BLOB",
        }
    }

    fn text_test(&self, op: Op, column: &str, needle: &str, params: &mut Params) -> String {
        let chars = i64::try_from(needle.chars().count()).unwrap_or(i64::MAX);
        match op {
            Op::Prefix => {
                let (a, b) = (
                    params.add(self, Cell::int(chars)),
                    params.add(self, Cell::text(needle)),
                );
                format!("substr({column}, 1, {a}) = {b}")
            }
            Op::Suffix if chars == 0 => format!("{column} IS NOT NULL"),
            Op::Suffix => {
                let (a, b) = (
                    params.add(self, Cell::int(chars)),
                    params.add(self, Cell::text(needle)),
                );
                format!("substr({column}, -{a}) = {b}")
            }
            _ => {
                let a = params.add(self, Cell::text(needle));
                format!("instr({column}, {a}) > 0")
            }
        }
    }

    fn matches(
        &self,
        table: &str,
        column: &str,
        words: &[String],
        params: &mut Params,
    ) -> Option<String> {
        if table != "events" || column != SEARCH_COLUMN {
            return None;
        }
        let query: Vec<String> = words.iter().map(|w| format!("\"{w}\"")).collect();
        let mark = params.add(self, Cell::text(query.join(" ")));
        Some(format!(
            "rowid IN (SELECT rowid FROM {SEARCH_TABLE} WHERE {SEARCH_TABLE} MATCH {mark})"
        ))
    }
}
