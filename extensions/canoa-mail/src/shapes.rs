//! Two argument types the mail tools read: a whole number inside bounds, and a list of text that may be given as one text. Each says
//! its bounds in its schema, so the agent reads what the call enforces.

use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use coqui_acp_api::guatiao::schema::KindBuilder;
use coqui_acp_api::guatiao::{Alloc, FromValue, MapError, Schema, ToValue, Value, ValueError};

/// A whole number from `MIN` to `MAX`. A number under `MIN` is read as `MIN`; one over `MAX` is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bounded<const MIN: u64, const MAX: u64>(pub(crate) u64);

impl<const MIN: u64, const MAX: u64> Bounded<MIN, MAX> {
    /// The number as a count.
    pub(crate) fn get(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

impl<const MIN: u64, const MAX: u64> FromValue for Bounded<MIN, MAX> {
    fn from_value(value: &Value) -> Result<Self, MapError> {
        let number = u64::from_value(value)
            .map_err(|_| MapError::bad_value(alloc::format!("a whole number up to {MAX}")))?;
        if number > MAX {
            return Err(MapError::bad_value(alloc::format!(
                "a whole number up to {MAX}"
            )));
        }
        Ok(Self(number.max(MIN)))
    }
}

impl<const MIN: u64, const MAX: u64> ToValue for Bounded<MIN, MAX> {
    fn to_value_in(&self, alloc: Alloc) -> Result<Value, ValueError> {
        self.0.to_value_in(alloc)
    }
}

impl<const MIN: u64, const MAX: u64> Schema for Bounded<MIN, MAX> {
    fn kind(alloc: Alloc) -> KindBuilder {
        KindBuilder::int_range_in(
            alloc,
            i64::try_from(MIN).unwrap_or(i64::MAX),
            i64::try_from(MAX).unwrap_or(i64::MAX),
        )
    }
}

/// A list of text of `MIN` to `MAX` items (no ceiling when `MAX` is 0). One text stands for a list of one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Texts<const MIN: u64, const MAX: u64>(pub(crate) Vec<String>);

impl<const MIN: u64, const MAX: u64> FromValue for Texts<MIN, MAX> {
    fn from_value(value: &Value) -> Result<Self, MapError> {
        match Vec::<String>::from_value(value) {
            Ok(items) => Ok(Self(items)),
            Err(list) => String::from_value(value)
                .map(|one| Self(alloc::vec![one]))
                .map_err(|_| list),
        }
    }
}

impl<const MIN: u64, const MAX: u64> ToValue for Texts<MIN, MAX> {
    fn to_value_in(&self, alloc: Alloc) -> Result<Value, ValueError> {
        self.0.to_value_in(alloc)
    }
}

impl<const MIN: u64, const MAX: u64> Schema for Texts<MIN, MAX> {
    fn kind(alloc: Alloc) -> KindBuilder {
        let mut kind = KindBuilder::list_in(alloc, KindBuilder::string_in(alloc));
        if MIN > 0 {
            kind = kind.min_items(MIN);
        }
        if MAX > 0 {
            kind = kind.max_items(MAX);
        }
        kind
    }
}

/// `value` unless it is blank: the text a tool argument holds, where an empty or white-space text says nothing.
pub(crate) fn said(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

/// Why a text is not a date: `YYYY-MM-DD`, or a longer ISO time.
pub(crate) fn date(name: &str, value: Option<String>) -> Result<Option<String>, String> {
    let Some(value) = said(value) else {
        return Ok(None);
    };
    let value = value.trim();
    let ok = value.len() >= 10
        && value.len() <= 40
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | 'T' | 'Z' | '+' | '.'));
    if ok {
        Ok(Some(value.to_string()))
    } else {
        Err(alloc::format!("{name} is a date, YYYY-MM-DD"))
    }
}
