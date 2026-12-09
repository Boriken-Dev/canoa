//! Word's tools: the document in the active window, read and changed through the Word object model of the process this add-in runs
//! in. The names and shapes are the web add-in's (`clients/office/taskpane/tools-word.js`) where they overlap; every change asks
//! the person first.

use guatiao::{FromValue, Schema, ToValue};

use super::model::{Datum, Obj, clean, clean_line};
use super::tool::{Access, Tool};
use crate::text::Said;

/// The most characters of the document one call answers.
const MAX_TEXT: u64 = 500_000;
/// Characters when the call does not say.
const DEFAULT_TEXT: u64 = 100_000;
/// The most comments listed.
const MAX_COMMENTS: i64 = 500;

/// The tools Word offers.
#[must_use]
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new::<TextArgs, TextReply>(
            "word_get_text",
            "The text of the open Word document, in pages of max_chars from offset. Read only.",
            Access::Read,
            |_, _| Said::none(),
            get_text,
        ),
        Tool::new::<NoArgs, SelectionReply>(
            "word_get_selection",
            "The text the person has selected in the open Word document (empty when nothing is selected). Read only.",
            Access::Read,
            |_, _| Said::none(),
            |app, _| get_selection(app),
        ),
        Tool::new::<InsertArgs, Inserted>(
            "word_insert_text",
            "Inserts text into the open Word document at the start or end of the selection or of the document. The person is asked first.",
            Access::Write,
            |_, args| {
                let place = args.location.as_deref().unwrap_or("selection_end");
                let text = clean_line(&args.text, 160);
                Said::new(
                    format!("Insert at {place}: {text}"),
                    format!("Insertar en {place}: {text}"),
                )
            },
            insert_text,
        ),
        Tool::new::<ReplaceArgs, Replaced>(
            "word_replace_selection",
            "Replaces the text the person has selected in the open Word document. The person is asked first.",
            Access::Write,
            |_, args| {
                let text = clean_line(&args.text, 160);
                Said::new(
                    format!("Replace the selection with: {text}"),
                    format!("Reemplazar la selección por: {text}"),
                )
            },
            replace_selection,
        ),
        Tool::new::<NoArgs, CommentsReply>(
            "word_list_comments",
            "The comments of the open Word document: author, date, text and whether each is resolved. Read only.",
            Access::Read,
            |_, _| Said::none(),
            |app, _| list_comments(app),
        ),
        Tool::new::<CommentArgs, Commented>(
            "word_add_comment",
            "Adds a comment on the text the person has selected in the open Word document. The person is asked first.",
            Access::Write,
            |_, args| {
                let text = clean_line(&args.text, 160);
                Said::new(
                    format!("Comment on the selection: {text}"),
                    format!("Comentar la selección: {text}"),
                )
            },
            add_comment,
        ),
    ]
}

/// No arguments.
#[derive(FromValue, Schema, Debug)]
pub struct NoArgs {}

/// What `word_get_text` takes.
#[derive(FromValue, Schema, Debug)]
pub struct TextArgs {
    /// Where to start, in characters. Default 0.
    pub offset: Option<u64>,
    /// The most characters to answer. Default 100000, at most 500000.
    pub max_chars: Option<u64>,
}

/// The document's text.
#[derive(ToValue, Debug)]
pub struct TextReply {
    /// The document's name.
    pub document: String,
    /// The text.
    pub text: String,
    /// Where `text` starts.
    pub offset: u64,
    /// The document's length in characters.
    pub length: u64,
    /// Where the next page starts, when the text goes on.
    pub next_offset: Option<u64>,
}

/// The selection.
#[derive(ToValue, Debug)]
pub struct SelectionReply {
    /// The selected text.
    pub text: String,
    /// Whether nothing is selected.
    pub is_empty: bool,
}

/// What `word_insert_text` takes.
#[derive(FromValue, Schema, Debug)]
pub struct InsertArgs {
    /// The text to insert.
    pub text: String,
    /// `selection_start`, `selection_end`, `document_start` or `document_end`. Default `selection_end`.
    pub location: Option<String>,
}

/// What an insertion answers.
#[derive(ToValue, Debug)]
pub struct Inserted {
    /// How many characters went in.
    pub inserted: u64,
}

/// What `word_replace_selection` takes.
#[derive(FromValue, Schema, Debug)]
pub struct ReplaceArgs {
    /// The replacement text.
    pub text: String,
}

/// What a replacement answers.
#[derive(ToValue, Debug)]
pub struct Replaced {
    /// The selection was replaced.
    pub replaced: bool,
}

/// A comment of the document.
#[derive(ToValue, Debug)]
pub struct CommentRow {
    /// Its number in the document.
    pub id: i64,
    /// Who wrote it.
    pub author: String,
    /// When.
    pub date: Option<String>,
    /// What it says.
    pub text: String,
    /// Whether it is resolved.
    pub resolved: bool,
}

/// The comments.
#[derive(ToValue, Debug)]
pub struct CommentsReply {
    /// The comments.
    pub comments: Vec<CommentRow>,
    /// Whether the document has more than are listed.
    pub truncated: bool,
}

/// What `word_add_comment` takes.
#[derive(FromValue, Schema, Debug)]
pub struct CommentArgs {
    /// The comment.
    pub text: String,
}

/// What a comment answers.
#[derive(ToValue, Debug)]
pub struct Commented {
    /// The comment was added.
    pub commented: bool,
}

fn document(app: &Obj) -> Result<Obj, String> {
    app.maybe_obj("ActiveDocument", &[])
        .ok()
        .flatten()
        .ok_or_else(|| "No document is open in Word.".to_owned())
}

fn selection(app: &Obj) -> Result<Obj, String> {
    app.obj("Selection", &[])
}

/// Word keeps a document's text with a carriage return for each paragraph and a final mark: the answer's lines end in `\n`.
fn plain(text: &str) -> String {
    clean(&text.replace("\r\n", "\n").replace('\r', "\n"), usize::MAX)
}

fn get_text(app: &Obj, args: &TextArgs) -> Result<TextReply, String> {
    let document = document(app)?;
    let all: Vec<char> = plain(&document.obj("Content", &[])?.text("Text")?)
        .chars()
        .collect();
    let length = all.len() as u64;
    let offset = args.offset.unwrap_or(0).min(length);
    let end = offset
        .saturating_add(args.max_chars.unwrap_or(DEFAULT_TEXT).min(MAX_TEXT))
        .min(length);
    let (start, end) = (
        usize::try_from(offset).unwrap_or(all.len()),
        usize::try_from(end).unwrap_or(all.len()),
    );
    Ok(TextReply {
        document: clean_line(&document.text("Name").unwrap_or_default(), 300),
        text: all[start..end].iter().collect(),
        offset,
        length,
        next_offset: (end < all.len()).then_some(end as u64),
    })
}

fn get_selection(app: &Obj) -> Result<SelectionReply, String> {
    document(app)?;
    let text = plain(&selection(app)?.text("Text")?);
    Ok(SelectionReply {
        is_empty: text.is_empty(),
        text,
    })
}

fn insert_text(app: &Obj, args: &InsertArgs) -> Result<Inserted, String> {
    if args.text.is_empty() {
        return Err("Give the text to insert.".to_owned());
    }
    let document = document(app)?;
    let at = match args.location.as_deref().unwrap_or("selection_end") {
        "selection_start" => selection(app)?.int("Start")?,
        "selection_end" => selection(app)?.int("End")?,
        "document_start" => 0,
        // The document's last paragraph mark stays last.
        "document_end" => (document.obj("Content", &[])?.int("End")? - 1).max(0),
        _ => {
            return Err(
                "location is one of selection_start, selection_end, document_start, document_end."
                    .to_owned(),
            );
        }
    };
    let range = document.call_obj("Range", &[Datum::Int(at), Datum::Int(at)])?;
    range.call("InsertAfter", &[Datum::Text(args.text.clone())])?;
    Ok(Inserted {
        inserted: args.text.chars().count() as u64,
    })
}

fn replace_selection(app: &Obj, args: &ReplaceArgs) -> Result<Replaced, String> {
    document(app)?;
    let selection = selection(app)?;
    if selection.text("Text")?.is_empty() {
        return Err("Nothing is selected to replace.".to_owned());
    }
    selection.set("Text", &[], args.text.clone())?;
    Ok(Replaced { replaced: true })
}

fn list_comments(app: &Obj) -> Result<CommentsReply, String> {
    let comments = document(app)?.obj("Comments", &[])?;
    let count = comments.count()?;
    let rows = (1..=count.min(MAX_COMMENTS))
        .filter_map(|index| {
            let comment = comments.item(index).ok()?;
            Some(CommentRow {
                id: index,
                author: clean_line(&comment.text("Author").unwrap_or_default(), 200),
                date: comment.date("Date").ok().flatten(),
                text: comment
                    .obj("Range", &[])
                    .and_then(|range| range.text("Text"))
                    .map(|text| plain(&text))
                    .unwrap_or_default(),
                resolved: comment.bool("Done").unwrap_or(false),
            })
        })
        .collect();
    Ok(CommentsReply {
        comments: rows,
        truncated: count > MAX_COMMENTS,
    })
}

fn add_comment(app: &Obj, args: &CommentArgs) -> Result<Commented, String> {
    if args.text.is_empty() {
        return Err("Give the comment.".to_owned());
    }
    let document = document(app)?;
    let selection = selection(app)?;
    if selection.text("Text")?.is_empty() {
        return Err("Select the text to comment on first.".to_owned());
    }
    let range = selection.obj("Range", &[])?;
    document.obj("Comments", &[])?.call(
        "Add",
        &[Datum::Object(range), Datum::Text(args.text.clone())],
    )?;
    Ok(Commented { commented: true })
}
