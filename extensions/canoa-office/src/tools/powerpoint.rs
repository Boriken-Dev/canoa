//! PowerPoint's tools: the presentation in the active window, read and changed through the PowerPoint object model of the process
//! this add-in runs in. The web add-in has none for PowerPoint; the shapes follow the other applications': reads answer, every change
//! asks the person first.

use guatiao::{FromValue, Schema, ToValue};

use super::model::{Datum, Obj, clean, clean_line};
use super::tool::{Access, Tool};
use crate::text::Said;

/// The most slides listed and the most shapes of a slide.
const MAX_SLIDES: i64 = 500;
const MAX_SHAPES: i64 = 200;
/// The most characters of one text.
const MAX_TEXT: usize = 100_000;

/// The tools PowerPoint offers.
#[must_use]
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new::<NoArgs, SlidesReply>(
            "powerpoint_list_slides",
            "The slides of the open presentation: number, title and layout. Read only.",
            Access::Read,
            |_, _| Said::none(),
            |app, _| list_slides(app),
        ),
        Tool::new::<SlideArgs, SlideReply>(
            "powerpoint_get_slide",
            "One slide of the open presentation: each shape's name, kind and text, and the speaker notes. Read only.",
            Access::Read,
            |_, _| Said::none(),
            get_slide,
        ),
        Tool::new::<NoArgs, SelectionReply>(
            "powerpoint_get_selection",
            "What the person has selected in the open presentation: slides, shapes or text, and the text when there is some. \
             Read only.",
            Access::Read,
            |_, _| Said::none(),
            |app, _| get_selection(app),
        ),
        Tool::new::<ShapeTextArgs, Changed>(
            "powerpoint_set_shape_text",
            "Replaces the text of one shape of a slide. The person is asked first.",
            Access::Write,
            |_, args| {
                let (shape, text) = (clean_line(&args.shape, 80), clean_line(&args.text, 160));
                let slide = args.slide;
                Said::new(
                    format!("Set the text of shape {shape} on slide {slide} to: {text}"),
                    format!("Poner en la forma {shape} de la diapositiva {slide} el texto: {text}"),
                )
            },
            set_shape_text,
        ),
        Tool::new::<NotesArgs, Changed>(
            "powerpoint_set_notes",
            "Replaces the speaker notes of a slide. The person is asked first.",
            Access::Write,
            |_, args| {
                let (slide, text) = (args.slide, clean_line(&args.text, 160));
                Said::new(
                    format!("Set the notes of slide {slide} to: {text}"),
                    format!("Poner en las notas de la diapositiva {slide} el texto: {text}"),
                )
            },
            set_notes,
        ),
    ]
}

/// No arguments.
#[derive(FromValue, Schema, Debug)]
pub struct NoArgs {}

/// A slide in a list.
#[derive(ToValue, Debug)]
pub struct SlideRow {
    /// Its place in the presentation, from 1.
    pub index: i64,
    /// Its title, when it has one.
    pub title: Option<String>,
    /// Its layout's name.
    pub layout: Option<String>,
}

/// The slides.
#[derive(ToValue, Debug)]
pub struct SlidesReply {
    /// The presentation's name.
    pub presentation: String,
    /// The slides.
    pub slides: Vec<SlideRow>,
    /// Whether there are more than are listed.
    pub truncated: bool,
}

/// What `powerpoint_get_slide` takes.
#[derive(FromValue, Schema, Debug)]
pub struct SlideArgs {
    /// The slide's number, from 1.
    pub slide: i64,
}

/// A shape of a slide.
#[derive(ToValue, Debug)]
pub struct ShapeRow {
    /// Its place in the slide's shapes, from 1.
    pub index: i64,
    /// Its name.
    pub name: String,
    /// Office's number for its kind (`MsoShapeType`).
    pub kind: Option<i64>,
    /// The text it holds, when it holds text.
    pub text: Option<String>,
}

/// A slide.
#[derive(ToValue, Debug)]
pub struct SlideReply {
    /// The slide's number.
    pub index: i64,
    /// Its shapes.
    pub shapes: Vec<ShapeRow>,
    /// Its speaker notes.
    pub notes: Option<String>,
}

/// The selection.
#[derive(ToValue, Debug)]
pub struct SelectionReply {
    /// `none`, `slides`, `shapes` or `text`.
    pub kind: String,
    /// The slides selected, by number.
    pub slides: Vec<i64>,
    /// The names of the shapes selected.
    pub shapes: Vec<String>,
    /// The selected text, for a text selection.
    pub text: Option<String>,
}

/// What `powerpoint_set_shape_text` takes.
#[derive(FromValue, Schema, Debug)]
pub struct ShapeTextArgs {
    /// The slide's number, from 1.
    pub slide: i64,
    /// The shape's name or its number on the slide, from powerpoint_get_slide.
    pub shape: String,
    /// The new text.
    pub text: String,
}

/// What `powerpoint_set_notes` takes.
#[derive(FromValue, Schema, Debug)]
pub struct NotesArgs {
    /// The slide's number, from 1.
    pub slide: i64,
    /// The new notes.
    pub text: String,
}

/// What a change answers.
#[derive(ToValue, Debug)]
pub struct Changed {
    /// The change was made.
    pub changed: bool,
}

fn presentation(app: &Obj) -> Result<Obj, String> {
    app.maybe_obj("ActivePresentation", &[])
        .ok()
        .flatten()
        .ok_or_else(|| "No presentation is open in PowerPoint.".to_owned())
}

fn slide_at(app: &Obj, index: i64) -> Result<Obj, String> {
    let slides = presentation(app)?.obj("Slides", &[])?;
    if index < 1 || index > slides.count()? {
        return Err(format!("The presentation has no slide {index}."));
    }
    slides.item(index)
}

/// The text of a shape that has a text frame.
fn text_of(shape: &Obj) -> Option<String> {
    if !shape.bool("HasTextFrame").unwrap_or(false) {
        return None;
    }
    let frame = shape.obj("TextFrame", &[]).ok()?;
    if !frame.bool("HasText").unwrap_or(true) {
        return Some(String::new());
    }
    let text = frame.obj("TextRange", &[]).ok()?.text("Text").ok()?;
    Some(clean(&text.replace('\r', "\n"), MAX_TEXT))
}

fn title_of(slide: &Obj) -> Option<String> {
    let shapes = slide.obj("Shapes", &[]).ok()?;
    if !shapes.bool("HasTitle").unwrap_or(false) {
        return None;
    }
    text_of(&shapes.obj("Title", &[]).ok()?).map(|title| clean_line(&title, 300))
}

/// The shape that holds the notes: the second placeholder of the notes page, whose first is the slide's picture.
fn notes_shape(slide: &Obj) -> Option<Obj> {
    let placeholders = slide
        .obj("NotesPage", &[])
        .ok()?
        .obj("Shapes", &[])
        .ok()?
        .obj("Placeholders", &[])
        .ok()?;
    (placeholders.count().ok()? >= 2).then(|| placeholders.item(2).ok())?
}

fn list_slides(app: &Obj) -> Result<SlidesReply, String> {
    let presentation = presentation(app)?;
    let slides = presentation.obj("Slides", &[])?;
    let count = slides.count()?;
    let rows = (1..=count.min(MAX_SLIDES))
        .filter_map(|index| {
            let slide = slides.item(index).ok()?;
            Some(SlideRow {
                index,
                title: title_of(&slide),
                layout: slide
                    .obj("CustomLayout", &[])
                    .and_then(|layout| layout.text("Name"))
                    .ok()
                    .map(|name| clean_line(&name, 100)),
            })
        })
        .collect();
    Ok(SlidesReply {
        presentation: clean_line(&presentation.text("Name").unwrap_or_default(), 300),
        slides: rows,
        truncated: count > MAX_SLIDES,
    })
}

fn get_slide(app: &Obj, args: &SlideArgs) -> Result<SlideReply, String> {
    let slide = slide_at(app, args.slide)?;
    let shapes = slide.obj("Shapes", &[])?;
    let rows = (1..=shapes.count()?.min(MAX_SHAPES))
        .filter_map(|index| {
            let shape = shapes.item(index).ok()?;
            Some(ShapeRow {
                index,
                name: clean_line(&shape.text("Name").unwrap_or_default(), 200),
                kind: shape.int("Type").ok(),
                text: text_of(&shape),
            })
        })
        .collect();
    Ok(SlideReply {
        index: args.slide,
        shapes: rows,
        notes: notes_shape(&slide).and_then(|shape| text_of(&shape)),
    })
}

fn get_selection(app: &Obj) -> Result<SelectionReply, String> {
    presentation(app)?;
    let selection = app.obj("ActiveWindow", &[])?.obj("Selection", &[])?;
    let mut reply = SelectionReply {
        kind: "none".to_owned(),
        slides: Vec::new(),
        shapes: Vec::new(),
        text: None,
    };
    match selection.int("Type")? {
        1 => {
            reply.kind = "slides".to_owned();
            let range = selection.obj("SlideRange", &[])?;
            reply.slides = (1..=range.count()?.min(MAX_SLIDES))
                .filter_map(|at| range.item(at).ok()?.int("SlideIndex").ok())
                .collect();
        }
        2 => {
            reply.kind = "shapes".to_owned();
            let range = selection.obj("ShapeRange", &[])?;
            reply.shapes = (1..=range.count()?.min(MAX_SHAPES))
                .filter_map(|at| range.item(at).ok()?.text("Name").ok())
                .map(|name| clean_line(&name, 200))
                .collect();
        }
        3 => {
            reply.kind = "text".to_owned();
            let text = selection.obj("TextRange", &[])?.text("Text")?;
            reply.text = Some(clean(&text.replace('\r', "\n"), MAX_TEXT));
        }
        _ => {}
    }
    Ok(reply)
}

fn set_shape_text(app: &Obj, args: &ShapeTextArgs) -> Result<Changed, String> {
    let shapes = slide_at(app, args.slide)?.obj("Shapes", &[])?;
    let key = match args.shape.trim().parse::<i64>() {
        Ok(index) => Datum::Int(index),
        Err(_) => Datum::Text(args.shape.clone()),
    };
    let shape = shapes
        .obj("Item", &[key])
        .map_err(|_| "The slide has no such shape.".to_owned())?;
    if !shape.bool("HasTextFrame").unwrap_or(false) {
        return Err("That shape holds no text.".to_owned());
    }
    shape.obj("TextFrame", &[])?.obj("TextRange", &[])?.set(
        "Text",
        &[],
        args.text.replace('\n', "\r"),
    )?;
    Ok(Changed { changed: true })
}

fn set_notes(app: &Obj, args: &NotesArgs) -> Result<Changed, String> {
    let shape = notes_shape(&slide_at(app, args.slide)?)
        .ok_or_else(|| "The slide has no notes to write in.".to_owned())?;
    shape.obj("TextFrame", &[])?.obj("TextRange", &[])?.set(
        "Text",
        &[],
        args.text.replace('\n', "\r"),
    )?;
    Ok(Changed { changed: true })
}
