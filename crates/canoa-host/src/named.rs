//! A table of named entries, in the file's order, described by guatiao: the shape of `[host.agents]`, of `[assist_harness]`, of a
//! profile's `[env]` and of every other table whose keys are the person's own names.

use alloc::string::String;

use coqui_acp_api::guatiao::schema::KindBuilder;
use coqui_acp_api::guatiao::{
    Alloc, FromValue, Map, MapError, Schema, Tag, ToValue, TryAsRef, Value, ValueError,
};
use indexmap::IndexMap;

/// A table of named entries, in the file's order.
pub(crate) struct Named<T>(IndexMap<String, T>);

impl<T> Default for Named<T> {
    fn default() -> Self {
        Self(IndexMap::new())
    }
}

impl<T> Named<T> {
    /// The entries, in the file's order.
    pub(crate) fn into_inner(self) -> IndexMap<String, T> {
        self.0
    }
}

impl<T> core::ops::Deref for Named<T> {
    type Target = IndexMap<String, T>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> IntoIterator for Named<T> {
    type Item = (String, T);
    type IntoIter = indexmap::map::IntoIter<String, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<T: FromValue> FromValue for Named<T> {
    fn from_value(value: &Value) -> Result<Self, MapError> {
        let table = TryAsRef::<Map>::try_as_ref(value)
            .ok_or_else(|| MapError::wrong_type(Tag::GUATIAO_MAP, value))?;
        let mut named = IndexMap::with_capacity(table.len());
        for entry in table.iter() {
            let each = T::from_value(entry.value()).map_err(|error| error.at_key(entry.key()))?;
            named.insert(entry.key().to_owned(), each);
        }
        Ok(Self(named))
    }
}

impl<T: ToValue> ToValue for Named<T> {
    fn to_value_in(&self, alloc: Alloc) -> Result<Value, ValueError> {
        let mut table = Map::new_in(alloc);
        for (name, each) in &self.0 {
            table.try_set(name, each.to_value_in(alloc)?)?;
        }
        Ok(table.into())
    }
}

impl<T: Schema> Schema for Named<T> {
    fn kind(alloc: Alloc) -> KindBuilder {
        KindBuilder::map_of_in(alloc, T::kind(alloc))
    }
}
