//! Excel's tools: the workbook in the active window, read and changed through the Excel object model of the process this add-in runs
//! in. The names and shapes are the web add-in's (`clients/office/taskpane/tools-excel.js`) where they overlap; writing a range asks
//! the person first.

use guatiao::{FromValue, Schema, ToValue};

use super::model::{Datum, Obj, clean, clean_line};
use super::tool::{Access, Tool};
use crate::text::Said;

/// The most cells one answer carries, and the most one write takes.
const MAX_CELLS: usize = 50_000;

/// The tools Excel offers.
#[must_use]
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new::<NoArgs, RangeReply>(
            "excel_get_selection",
            "The cells the person has selected in the open workbook: their address, values and formulas. Read only.",
            Access::Read,
            |_, _| Said::none(),
            |app, _| {
                let selection = book(app)
                    .and_then(|_| app.obj("Selection", &[]))
                    .map_err(|_| "No cells are selected in Excel.".to_owned())?;
                range_reply(&selection)
            },
        ),
        Tool::new::<NoArgs, TablesReply>(
            "excel_list_tables",
            "The tables of the open workbook, with the sheet and range each is on. Read only.",
            Access::Read,
            |_, _| Said::none(),
            |app, _| list_tables(app),
        ),
        Tool::new::<TableArgs, TableReply>(
            "excel_get_table",
            "The header and rows of one table of the open workbook. Read only.",
            Access::Read,
            |_, _| Said::none(),
            get_table,
        ),
        Tool::new::<AddressArgs, RangeReply>(
            "excel_read_range",
            "The values and formulas of a range of the open workbook, such as Sheet1!A1:C20 (the active sheet when no sheet is \
             named). Read only.",
            Access::Read,
            |_, _| Said::none(),
            |app, args| range_reply(&range_of(app, &args.address)?),
        ),
        Tool::new::<WriteArgs, Written>(
            "excel_write_range",
            "Writes values into a range of the open workbook, as the person would type them: a text starting with = is a formula, \
             a number, TRUE or a date is read as one (start it with ' to keep it text). The rows must fit the range exactly. The \
             person is asked first.",
            Access::Write,
            |_, args| {
                let rows = args.values.len();
                let columns = args.values.first().map_or(0, Vec::len);
                let address = clean_line(&args.address, 120);
                let plural = if rows == 1 { "" } else { "s" };
                Said::new(
                    format!("Write {rows} row{plural} of {columns} to {address}"),
                    format!("Escribir {rows} fila{plural} de {columns} en {address}"),
                )
            },
            write_range,
        ),
    ]
}

/// No arguments.
#[derive(FromValue, Schema, Debug)]
pub struct NoArgs {}

/// A cell's value.
#[derive(FromValue, ToValue, Schema, Debug, Clone, PartialEq)]
#[map(untagged)]
pub enum Cell {
    /// A number.
    Number(f64),
    /// A truth value.
    Bool(bool),
    /// Text, or a formula starting with `=`.
    Text(String),
}

/// A range's cells.
#[derive(ToValue, Debug)]
pub struct RangeReply {
    /// The sheet's name.
    pub sheet: String,
    /// The range's address, such as `A1:C5`.
    pub address: String,
    /// How many rows.
    pub rows: u64,
    /// How many columns.
    pub columns: u64,
    /// The values, by row; an empty cell is null.
    pub values: Vec<Vec<Option<Cell>>>,
    /// The formulas, by row (a cell with none has its value).
    pub formulas: Vec<Vec<Option<String>>>,
    /// Whether the range is larger than an answer carries and rows were left out.
    pub truncated: bool,
}

/// A table.
#[derive(ToValue, Debug)]
pub struct TableRow {
    /// The table's name.
    pub name: String,
    /// The sheet it is on.
    pub sheet: String,
    /// Its range.
    pub address: String,
    /// How many rows, the header not counted.
    pub rows: u64,
    /// How many columns.
    pub columns: u64,
}

/// The tables.
#[derive(ToValue, Debug)]
pub struct TablesReply {
    /// The tables.
    pub tables: Vec<TableRow>,
}

/// What `excel_get_table` takes.
#[derive(FromValue, Schema, Debug)]
pub struct TableArgs {
    /// The table's name from excel_list_tables.
    pub name: String,
}

/// A table's content.
#[derive(ToValue, Debug)]
pub struct TableReply {
    /// The table's name.
    pub name: String,
    /// Its range.
    pub address: String,
    /// The header row.
    pub header: Vec<Option<Cell>>,
    /// The rows under it.
    pub rows: Vec<Vec<Option<Cell>>>,
    /// Whether rows were left out.
    pub truncated: bool,
}

/// What `excel_read_range` takes.
#[derive(FromValue, Schema, Debug)]
pub struct AddressArgs {
    /// Such as `Sheet1!A1:C5` or `'My sheet'!A1`; the active sheet when no sheet is named.
    pub address: String,
}

/// What `excel_write_range` takes.
#[derive(FromValue, Schema, Debug)]
pub struct WriteArgs {
    /// Such as `Sheet1!A1:B2`; the active sheet when no sheet is named.
    pub address: String,
    /// Rows of cell values, every row the same length.
    pub values: Vec<Vec<Cell>>,
}

/// What a write answers.
#[derive(ToValue, Debug)]
pub struct Written {
    /// The range written.
    pub written: String,
    /// How many cells.
    pub cells: u64,
}

fn book(app: &Obj) -> Result<Obj, String> {
    app.maybe_obj("ActiveWorkbook", &[])
        .ok()
        .flatten()
        .ok_or_else(|| "No workbook is open in Excel.".to_owned())
}

/// `Sheet1!A1:B2` or `'My sheet'!A1` as a sheet name (or none) and the cells.
fn split_address(address: &str) -> Result<(Option<String>, String), String> {
    let text = address.trim();
    if text.is_empty() {
        return Err("Give an address such as Sheet1!A1:C5.".to_owned());
    }
    Ok(match text.rfind('!') {
        None => (None, text.to_owned()),
        Some(bang) => {
            let sheet = &text[..bang];
            let sheet = sheet
                .strip_prefix('\'')
                .and_then(|inner| inner.strip_suffix('\''))
                .map_or_else(|| sheet.to_owned(), |inner| inner.replace("''", "'"));
            (Some(sheet), text[bang + 1..].to_owned())
        }
    })
}

fn range_of(app: &Obj, address: &str) -> Result<Obj, String> {
    let (sheet, cells) = split_address(address)?;
    let book = book(app)?;
    let sheet = match sheet {
        Some(name) => book
            .obj("Worksheets", &[])?
            .item_named(&name)
            .map_err(|_| {
                format!(
                    "The workbook has no sheet called {}.",
                    clean_line(&name, 100)
                )
            })?,
        None => book.obj("ActiveSheet", &[])?,
    };
    sheet
        .call_obj("Range", &[Datum::Text(cells)])
        .map_err(|_| format!("{} is not an address.", clean_line(address, 100)))
}

/// A range's `Value2` or `Formula` as rows: a one-cell range answers a scalar.
fn grid(value: Datum) -> Vec<Vec<Datum>> {
    match value {
        Datum::Rows(rows) => rows,
        other => vec![vec![other]],
    }
}

fn cell_of(value: &Datum) -> Option<Cell> {
    match value {
        Datum::Null | Datum::Rows(_) | Datum::Object(_) => None,
        Datum::Bool(truth) => Some(Cell::Bool(*truth)),
        #[allow(clippy::cast_precision_loss, reason = "a cell's number")]
        Datum::Int(number) => Some(Cell::Number(*number as f64)),
        Datum::Float(number) | Datum::Date(number) => Some(Cell::Number(*number)),
        Datum::Text(text) => (!text.is_empty()).then(|| Cell::Text(clean(text, 32_767))),
    }
}

fn cells_of(rows: &[Vec<Datum>]) -> Vec<Vec<Option<Cell>>> {
    rows.iter()
        .map(|row| row.iter().map(cell_of).collect())
        .collect()
}

/// The first `MAX_CELLS` cells, by whole rows, and whether any were left out.
fn limit(mut rows: Vec<Vec<Datum>>) -> (Vec<Vec<Datum>>, bool) {
    let width = rows.first().map_or(1, Vec::len).max(1);
    let most = (MAX_CELLS / width).max(1);
    let cut = rows.len() > most;
    rows.truncate(most);
    (rows, cut)
}

fn range_reply(range: &Obj) -> Result<RangeReply, String> {
    let (values, truncated) = limit(grid(range.get("Value2", &[])?));
    let formulas = grid(range.get("Formula", &[])?);
    let formulas: Vec<Vec<Option<String>>> = formulas
        .into_iter()
        .take(values.len())
        .map(|row| {
            row.into_iter()
                .map(|cell| Some(clean(&cell.into_text(), 32_767)).filter(|text| !text.is_empty()))
                .collect()
        })
        .collect();
    Ok(RangeReply {
        sheet: clean_line(
            &range
                .obj("Worksheet", &[])
                .and_then(|sheet| sheet.text("Name"))
                .unwrap_or_default(),
            100,
        ),
        address: range
            .get("Address", &[Datum::Bool(false), Datum::Bool(false)])?
            .into_text(),
        rows: range.obj("Rows", &[])?.count()?.unsigned_abs(),
        columns: range.obj("Columns", &[])?.count()?.unsigned_abs(),
        values: cells_of(&values),
        formulas,
        truncated,
    })
}

fn each_table(app: &Obj) -> Result<Vec<(String, Obj)>, String> {
    let sheets = book(app)?.obj("Worksheets", &[])?;
    let mut tables = Vec::new();
    for sheet_at in 1..=sheets.count()? {
        let sheet = sheets.item(sheet_at)?;
        let name = clean_line(&sheet.text("Name").unwrap_or_default(), 100);
        let Ok(list) = sheet.obj("ListObjects", &[]) else {
            continue;
        };
        for table_at in 1..=list.count().unwrap_or(0) {
            if let Ok(table) = list.item(table_at) {
                tables.push((name.clone(), table));
            }
        }
    }
    Ok(tables)
}

fn list_tables(app: &Obj) -> Result<TablesReply, String> {
    let tables = each_table(app)?
        .into_iter()
        .filter_map(|(sheet, table)| {
            let range = table.obj("Range", &[]).ok()?;
            Some(TableRow {
                name: clean_line(&table.text("Name").ok()?, 100),
                sheet,
                address: range
                    .get("Address", &[Datum::Bool(false), Datum::Bool(false)])
                    .ok()?
                    .into_text(),
                rows: range
                    .obj("Rows", &[])
                    .ok()?
                    .count()
                    .ok()?
                    .unsigned_abs()
                    .saturating_sub(1),
                columns: range.obj("Columns", &[]).ok()?.count().ok()?.unsigned_abs(),
            })
        })
        .collect();
    Ok(TablesReply { tables })
}

fn get_table(app: &Obj, args: &TableArgs) -> Result<TableReply, String> {
    let (_, table) = each_table(app)?
        .into_iter()
        .find(|(_, table)| table.text("Name").is_ok_and(|name| name == args.name))
        .ok_or_else(|| "The workbook has no table of that name.".to_owned())?;
    let range = table.obj("Range", &[])?;
    let (rows, truncated) = limit(grid(range.get("Value2", &[])?));
    let mut cells = cells_of(&rows);
    let header = if cells.is_empty() {
        Vec::new()
    } else {
        cells.remove(0)
    };
    Ok(TableReply {
        name: args.name.clone(),
        address: range
            .get("Address", &[Datum::Bool(false), Datum::Bool(false)])?
            .into_text(),
        header,
        rows: cells,
        truncated,
    })
}

fn write_value(cell: &Cell) -> Datum {
    match cell {
        Cell::Number(number) => Datum::Float(*number),
        Cell::Bool(truth) => Datum::Bool(*truth),
        Cell::Text(text) => Datum::Text(text.clone()),
    }
}

fn write_range(app: &Obj, args: &WriteArgs) -> Result<Written, String> {
    let rows = args.values.len();
    let columns = args.values.first().map_or(0, Vec::len);
    if rows == 0 || columns == 0 || args.values.iter().any(|row| row.len() != columns) {
        return Err("values is rows of cells, every row the same length.".to_owned());
    }
    if rows * columns > MAX_CELLS {
        return Err(format!("A write takes at most {MAX_CELLS} cells."));
    }
    let range = range_of(app, &args.address)?;
    let (have_rows, have_columns) = (
        range.obj("Rows", &[])?.count()?.unsigned_abs() as usize,
        range.obj("Columns", &[])?.count()?.unsigned_abs() as usize,
    );
    if (have_rows, have_columns) != (rows, columns) {
        return Err(format!(
            "{} is {have_rows} by {have_columns} and the values are {rows} by {columns}.",
            clean_line(&args.address, 100)
        ));
    }
    let values = args
        .values
        .iter()
        .map(|row| row.iter().map(write_value).collect())
        .collect();
    range.set("Formula", &[], Datum::Rows(values))?;
    Ok(Written {
        written: range
            .get("Address", &[Datum::Bool(false), Datum::Bool(false)])?
            .into_text(),
        cells: (rows * columns) as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::split_address;

    #[test]
    fn an_address_names_a_sheet_the_way_excel_writes_it() {
        assert_eq!(
            split_address("Sheet1!A1:B2").unwrap(),
            (Some("Sheet1".to_owned()), "A1:B2".to_owned())
        );
        assert_eq!(
            split_address("'My ''big'' sheet'!C3").unwrap(),
            (Some("My 'big' sheet".to_owned()), "C3".to_owned())
        );
        assert_eq!(split_address("A1").unwrap(), (None, "A1".to_owned()));
        assert!(split_address("  ").is_err());
    }
}
