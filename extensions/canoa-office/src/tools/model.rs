//! Office's object model as the tools see it: objects with named members, late-bound as `IDispatch` is. [`Object`] is the one trait
//! the real COM calls (`dispatch.rs`) and the tests' stand-in (`standin.rs`) both sit behind, so every tool's mapping is written
//! once and runs against either.

use guatiao::Timestamp;
use std::fmt;
use std::rc::Rc;

/// A value that crosses the object model: what a property holds or a method takes and returns.
#[derive(Clone, Debug)]
pub enum Datum {
    /// No value (`VT_EMPTY`, `VT_NULL`, `Nothing`).
    Null,
    /// A truth value.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A number with a fraction.
    Float(f64),
    /// A date and time as OLE keeps them: days since 1899-12-30, the time of day in the fraction.
    Date(f64),
    /// Text.
    Text(String),
    /// A two-dimensional array (a range's `Value2`), by row.
    Rows(Vec<Vec<Datum>>),
    /// An object of the model.
    Object(Obj),
}

impl Datum {
    /// The value as text: text as it is, a number or truth value written out, nothing as the empty text.
    #[must_use]
    pub fn into_text(self) -> String {
        match self {
            Self::Text(text) => text,
            Self::Int(number) => number.to_string(),
            Self::Float(number) => number.to_string(),
            Self::Bool(truth) => truth.to_string(),
            Self::Date(date) => ole_date_text(date),
            Self::Null | Self::Rows(_) | Self::Object(_) => String::new(),
        }
    }

    /// The value as a whole number, when it is a number.
    #[must_use]
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(number) => Some(*number),
            #[allow(
                clippy::cast_possible_truncation,
                reason = "a float that holds a whole number"
            )]
            Self::Float(number) if number.fract() == 0.0 => Some(*number as i64),
            _ => None,
        }
    }

    /// The value as a truth value, when it is one.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(truth) => Some(*truth),
            Self::Int(number) => Some(*number != 0),
            _ => None,
        }
    }

    /// Whether this is no value.
    #[must_use]
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

impl From<&str> for Datum {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Datum {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<i64> for Datum {
    fn from(number: i64) -> Self {
        Self::Int(number)
    }
}

impl From<bool> for Datum {
    fn from(truth: bool) -> Self {
        Self::Bool(truth)
    }
}

/// An OLE date as `YYYY-MM-DDTHH:MM:SS` (local time, as Office keeps it), the form the tools answer in.
#[must_use]
pub fn ole_date_text(date: f64) -> String {
    if !date.is_finite() {
        return String::new();
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a day count and a second of the day"
    )]
    let (days, seconds) = {
        let whole = date.floor();
        (whole as i64, ((date - whole) * 86_400.0).round() as i64)
    };
    // Days from 1899-12-30 to 1970-01-01 are 25 569.
    let unix_days = days.saturating_sub(25_569) + i64::from(seconds >= 86_400);
    let Some(date) = unix_days
        .checked_mul(86_400)
        .and_then(|at| Timestamp::from_unix(at, 0).ok())
        .map(Timestamp::date_utc)
    else {
        return String::new();
    };
    let (year, month, day) = (date.year(), date.month(), date.day());
    let seconds = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

/// An object of Office's model, reached by member name.
///
/// A member is a property or a method, as `IDispatch` makes no difference. Every call may fail with Office's own words.
pub trait Object {
    /// The property `name` (with `args` for an indexed one such as `Item`), or a method that answers a value.
    ///
    /// # Errors
    ///
    /// Office's refusal, in its words.
    fn get(&self, name: &str, args: &[Datum]) -> Result<Datum, String>;

    /// The method `name` with `args`.
    ///
    /// # Errors
    ///
    /// Office's refusal, in its words.
    fn call(&self, name: &str, args: &[Datum]) -> Result<Datum, String>;

    /// Sets the property `name` (indexed by `args`) to `value`.
    ///
    /// # Errors
    ///
    /// Office's refusal, in its words.
    fn set(&self, name: &str, args: &[Datum], value: Datum) -> Result<(), String>;

    /// The object as COM holds it, for one that is Office's; a stand-in has none, so it cannot be passed as a method's argument.
    fn as_dispatch(&self) -> Option<windows::Win32::System::Com::IDispatch> {
        None
    }
}

/// A shared handle on an [`Object`], with the reads the tools make of it.
#[derive(Clone)]
pub struct Obj(Rc<dyn Object>);

impl fmt::Debug for Obj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Obj")
    }
}

impl Obj {
    /// A handle on `object`.
    #[must_use]
    pub fn new(object: impl Object + 'static) -> Self {
        Self(Rc::new(object))
    }

    /// The property or indexed property `name`.
    ///
    /// # Errors
    ///
    /// Office's refusal, naming the member.
    pub fn get(&self, name: &str, args: &[Datum]) -> Result<Datum, String> {
        self.0
            .get(name, args)
            .map_err(|why| format!("{name}: {why}"))
    }

    /// The method `name`.
    ///
    /// # Errors
    ///
    /// Office's refusal, naming the member.
    pub fn call(&self, name: &str, args: &[Datum]) -> Result<Datum, String> {
        self.0
            .call(name, args)
            .map_err(|why| format!("{name}: {why}"))
    }

    /// Sets the property `name`.
    ///
    /// # Errors
    ///
    /// Office's refusal, naming the member.
    pub fn set(&self, name: &str, args: &[Datum], value: impl Into<Datum>) -> Result<(), String> {
        self.0
            .set(name, args, value.into())
            .map_err(|why| format!("{name}: {why}"))
    }

    /// The property `name`, as an object.
    ///
    /// # Errors
    ///
    /// When it cannot be read or is not an object.
    pub fn obj(&self, name: &str, args: &[Datum]) -> Result<Self, String> {
        match self.get(name, args)? {
            Datum::Object(object) => Ok(object),
            _ => Err(format!("{name}: there is no such object")),
        }
    }

    /// The property `name`, as an object, or `None` when it is empty.
    ///
    /// # Errors
    ///
    /// When it cannot be read.
    pub fn maybe_obj(&self, name: &str, args: &[Datum]) -> Result<Option<Self>, String> {
        Ok(match self.get(name, args)? {
            Datum::Object(object) => Some(object),
            _ => None,
        })
    }

    /// The method `name`, as an object.
    ///
    /// # Errors
    ///
    /// When it fails or answers no object.
    pub fn call_obj(&self, name: &str, args: &[Datum]) -> Result<Self, String> {
        match self.call(name, args)? {
            Datum::Object(object) => Ok(object),
            _ => Err(format!("{name}: there is no such object")),
        }
    }

    /// The property `name`, as text; nothing reads as the empty text.
    ///
    /// # Errors
    ///
    /// When it cannot be read.
    pub fn text(&self, name: &str) -> Result<String, String> {
        Ok(self.get(name, &[])?.into_text())
    }

    /// The property `name`, as text, or `None` when it is empty or cannot be read.
    #[must_use]
    pub fn text_or_none(&self, name: &str) -> Option<String> {
        self.text(name).ok().filter(|text| !text.is_empty())
    }

    /// The property `name`, as a whole number.
    ///
    /// # Errors
    ///
    /// When it cannot be read or is not a number.
    pub fn int(&self, name: &str) -> Result<i64, String> {
        self.get(name, &[])?
            .as_int()
            .ok_or_else(|| format!("{name}: not a number"))
    }

    /// The property `name`, as a truth value.
    ///
    /// # Errors
    ///
    /// When it cannot be read or is not one.
    pub fn bool(&self, name: &str) -> Result<bool, String> {
        self.get(name, &[])?
            .as_bool()
            .ok_or_else(|| format!("{name}: not a truth value"))
    }

    /// The property `name`, as a date and time text, or `None` when it is empty.
    ///
    /// # Errors
    ///
    /// When it cannot be read.
    pub fn date(&self, name: &str) -> Result<Option<String>, String> {
        Ok(match self.get(name, &[])? {
            Datum::Date(date) => Some(ole_date_text(date)),
            _ => None,
        })
    }

    /// The `Count` of a collection.
    ///
    /// # Errors
    ///
    /// When it cannot be read.
    pub fn count(&self) -> Result<i64, String> {
        self.int("Count")
    }

    /// The `index`th member of a collection (from 1), as `Item` gives it.
    ///
    /// # Errors
    ///
    /// When the collection has no such member.
    pub fn item(&self, index: i64) -> Result<Self, String> {
        self.obj("Item", &[Datum::Int(index)])
    }

    /// The member of a collection called `name`, as `Item` gives it.
    ///
    /// # Errors
    ///
    /// When the collection has no member of that name.
    pub fn item_named(&self, name: &str) -> Result<Self, String> {
        self.obj("Item", &[Datum::from(name)])
    }

    /// Whether two handles are one object.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// The object as COM holds it, when it is Office's.
    #[must_use]
    pub fn as_dispatch(&self) -> Option<windows::Win32::System::Com::IDispatch> {
        self.0.as_dispatch()
    }
}

/// The text with what could hide or reorder it taken out (control characters but a line break and a tab, and the format characters
/// bidirectional text and invisible joiners are made of), cut to `max` characters. What a message or a document says is data.
#[must_use]
pub fn clean(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| matches!(c, '\n' | '\t') || !(c.is_control() || is_format(*c)))
        .take(max)
        .collect()
}

/// A line of text (a name, a subject) cleaned and with every line break a space.
#[must_use]
pub fn clean_line(text: &str, max: usize) -> String {
    clean(&text.replace(['\r', '\n', '\t'], " "), max)
        .trim()
        .to_owned()
}

fn is_format(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ole_date_is_written_as_local_time() {
        assert_eq!(ole_date_text(25_569.0), "1970-01-01T00:00:00");
        assert_eq!(ole_date_text(46_365.5), "2026-12-09T12:00:00");
        assert_eq!(ole_date_text(f64::NAN), "");
    }

    #[test]
    fn the_days_around_excels_nonexistent_1900_leap_day_are_the_calendars() {
        // Excel counts a 29 February 1900 that did not exist; the serial numbers here are plain day counts from 1899-12-30.
        assert_eq!(ole_date_text(59.0), "1900-02-27T00:00:00");
        assert_eq!(ole_date_text(60.0), "1900-02-28T00:00:00");
        assert_eq!(ole_date_text(61.0), "1900-03-01T00:00:00");
        // A real leap day and a date before the epoch.
        assert_eq!(ole_date_text(47_178.0), "2029-03-01T00:00:00");
        assert_eq!(ole_date_text(46_812.0), "2028-02-29T00:00:00");
        assert_eq!(ole_date_text(-1.0), "1899-12-29T00:00:00");
        assert_eq!(ole_date_text(f64::MAX), "");
    }

    #[test]
    fn a_time_that_rounds_up_to_midnight_goes_to_the_next_day() {
        assert_eq!(ole_date_text(25_569.999_999_99), "1970-01-02T00:00:00");
    }

    #[test]
    fn text_from_a_message_loses_what_reorders_or_hides_it() {
        assert_eq!(clean("a\u{202E}b\u{200B}c\u{0007}d\ne", 100), "abcd\ne");
        assert_eq!(clean_line("  one\r\ntwo\t", 100), "one  two");
        assert_eq!(clean("abcdef", 3), "abc");
    }
}
