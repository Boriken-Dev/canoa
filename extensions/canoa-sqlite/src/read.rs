//! The read half of the store: a select a page at a time, the figures of an aggregate, and the statement a person writes.

use canoa::history_store::{
    AggFn, Aggregate, Cell, ColumnType, Order, Rows, Select, Sql, StoreError, next_cursor,
    plan_select,
};
use coqui_db::records::{Expr, Order as Ordering, Query};
use coqui_db::{ErrorKind, Value};

use crate::db::{Inner, SqliteDb, cell_of, filter_of, input_error, store_error, value_of};

/// How many rows one read of the database answers; the next read continues after the last of them.
const BATCH: usize = 32;

/// `order` as coqui-db reads it: empty values first ascending and last descending, the kind's nulls being the lowest.
fn order_of(order: &[Order]) -> Ordering {
    let mut out: Option<Ordering> = None;
    for by in order {
        out = Some(match (out, by.desc) {
            (None, false) => Ordering::asc(&by.column),
            (None, true) => Ordering::desc(&by.column),
            (Some(rest), false) => rest.then_asc(&by.column),
            (Some(rest), true) => rest.then_desc(&by.column),
        });
    }
    out.unwrap_or_else(Ordering::by_key)
}

impl SqliteDb {
    pub(crate) fn select_in(&self, inner: &mut Inner, select: &Select) -> Result<Rows, StoreError> {
        let loaded = self.loaded(inner)?;
        let (info, table) = loaded.find(&select.table)?;
        let mut plan = plan_select(info, select)?;
        if plan.empty {
            return Ok(Rows {
                columns: plan.columns,
                ..Rows::default()
            });
        }
        // The columns answered, then the ones only the order reads, which the cursor of a next page is made of.
        let mut fetched: Vec<String> = Vec::new();
        for name in plan
            .columns
            .iter()
            .chain(plan.order.iter().map(|by| &by.column))
        {
            if !fetched.contains(name) {
                fetched.push(name.clone());
            }
        }
        let names: Vec<&str> = fetched.iter().map(String::as_str).collect();
        let kinds: Vec<Option<ColumnType>> = fetched
            .iter()
            .map(|name| info.column(name).map(|c| c.kind))
            .collect();
        let answered: Vec<usize> = plan
            .columns
            .iter()
            .map(|name| fetched.iter().position(|f| f == name).unwrap_or(0))
            .collect();
        let order = order_of(&plan.order);
        let mut current = select.clone();
        let mut out: Vec<Vec<Cell>> = Vec::new();
        let mut last: Option<Vec<Cell>> = None;
        let mut bytes = 0_usize;
        let mut more = false;
        loop {
            // One row more than wanted says whether there is a next page.
            let size = (plan.limit - out.len()).saturating_add(1).min(BATCH);
            let mut query = Query::table(table)
                .columns(&names)
                .order(order.clone())
                .limit(size as u64);
            if let Some(filter) = filter_of(info, &plan.filter)? {
                query = query.filter(filter);
            }
            let rows: Vec<Vec<Value>> = inner
                .store
                .read(|tx| tx.select(&query))
                .map_err(|e| input_error(&e, self.busy_ms))?;
            let got = rows.len();
            for row in rows {
                let cells: Vec<Cell> = row
                    .into_iter()
                    .zip(&kinds)
                    .map(|(value, kind)| cell_of(*kind, value))
                    .collect();
                let width: usize = cells.iter().map(Cell::size).sum();
                if out.len() >= plan.limit || (!out.is_empty() && bytes + width > self.reply_bytes)
                {
                    more = true;
                    break;
                }
                bytes += width;
                out.push(answered.iter().map(|&at| cells[at].clone()).collect());
                last = Some(cells);
            }
            let Some(cells) = &last else {
                break;
            };
            if more || got < size {
                break;
            }
            // The batch was all wanted and there may be more: plan the select again after its last row.
            current.after = Some(next_cursor(&plan.order, &|name| {
                fetched
                    .iter()
                    .position(|f| f == name)
                    .and_then(|at| cells.get(at).cloned())
                    .unwrap_or(Cell::Null)
            }));
            plan = plan_select(info, &current)?;
            if plan.empty {
                break;
            }
        }
        let next = match (more, &last) {
            (true, Some(cells)) => Some(next_cursor(&plan.order, &|name| {
                fetched
                    .iter()
                    .position(|f| f == name)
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

    pub(crate) fn aggregate_in(
        &self,
        inner: &mut Inner,
        aggregate: &Aggregate,
    ) -> Result<Rows, StoreError> {
        let loaded = self.loaded(inner)?;
        let (info, table) = loaded.find(&aggregate.table)?;
        let filter = filter_of(info, &aggregate.filter)?;
        for name in aggregate
            .group_by
            .iter()
            .chain(aggregate.figures.iter().filter_map(|f| f.column.as_ref()))
        {
            if info.column(name).is_none() {
                return Err(StoreError::Bad(format!(
                    "the table {} has no column {name}",
                    info.name
                )));
            }
        }
        // A figure is named so that no column has its name, which the query would take for the column.
        let mut taken: Vec<String> = info.columns.iter().map(|c| c.name.to_lowercase()).collect();
        let mut kinds: Vec<Option<ColumnType>> = aggregate
            .group_by
            .iter()
            .map(|c| info.column(c).map(|c| c.kind))
            .collect();
        let mut items: Vec<Expr> = aggregate.group_by.iter().map(|c| Expr::column(c)).collect();
        for (at, figure) in aggregate.figures.iter().enumerate() {
            let mut name = format!("figure_{at}");
            while taken.contains(&name) {
                name.push('_');
            }
            taken.push(name.clone());
            let column = figure.column.as_deref();
            let kind = column.and_then(|c| info.column(c)).map(|c| c.kind);
            let (expr, out) = match (figure.func, column) {
                (AggFn::Count, None) => (Expr::count(), Some(ColumnType::Int)),
                (AggFn::Count, Some(c)) => {
                    (Expr::count_values(Expr::column(c)), Some(ColumnType::Int))
                }
                (_, None) => {
                    return Err(StoreError::Bad(format!("{} needs a column", figure.name)));
                }
                (AggFn::Sum, Some(c)) => {
                    if !matches!(kind, Some(ColumnType::Int | ColumnType::Real)) {
                        return Err(StoreError::Bad(format!(
                            "{} sums a column that is not a number",
                            figure.name
                        )));
                    }
                    (Expr::sum(Expr::column(c)), kind)
                }
                (AggFn::Min, Some(c)) => (Expr::min(Expr::column(c)), kind),
                (AggFn::Max, Some(c)) => (Expr::max(Expr::column(c)), kind),
            };
            items.push(expr.named(&name));
            kinds.push(out);
        }
        let mut query = Query::table(table).select(items);
        if let Some(filter) = filter {
            query = query.filter(filter);
        }
        if !aggregate.group_by.is_empty() {
            let group: Vec<&str> = aggregate.group_by.iter().map(String::as_str).collect();
            query = query.group_by(&group);
        }
        let rows: Vec<Vec<Value>> = inner
            .store
            .read(|tx| tx.select(&query))
            .map_err(|e| input_error(&e, self.busy_ms))?;
        let mut columns = aggregate.group_by.clone();
        columns.extend(aggregate.figures.iter().map(|f| f.name.clone()));
        Ok(Rows {
            columns,
            rows: rows
                .into_iter()
                .map(|row| {
                    row.into_iter()
                        .zip(&kinds)
                        .map(|(value, kind)| cell_of(*kind, value))
                        .collect()
                })
                .collect(),
            next: None,
        })
    }

    pub(crate) fn sql_in(&self, inner: &mut Inner, sql: &Sql) -> Result<Rows, StoreError> {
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
        let database = inner
            .store
            .database()
            .ok_or_else(|| StoreError::Gone("the database is closed".to_owned()))?;
        let params: Vec<Value> = sql.params.iter().map(value_of).collect();
        let answer = database
            .read_statement(&sql.text, &params)
            .map_err(|e| match e.kind() {
                ErrorKind::Usage | ErrorKind::Other => {
                    StoreError::Bad(format!("the statement is refused: {e}"))
                }
                _ => store_error(&e, self.busy_ms),
            })?;
        Ok(Rows {
            columns: answer.columns,
            rows: answer
                .rows
                .into_iter()
                .map(|row| {
                    row.into_values()
                        .into_iter()
                        .map(|value| cell_of(None, value))
                        .collect()
                })
                .collect(),
            next: None,
        })
    }
}
