//! A value of a type guatiao reads and writes, carried as a member or as the flattened members of a serde row.

use coqui_acp_api::guatiao::{FromValue, ToValue};
use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A `T` that a provider's kind describes with guatiao: written to the wire the way the kind writes it (`None` left out) and read
/// back through `T`, so a row names the type and not the members of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Typed<T>(pub T);

impl<T: ToValue> Serialize for Typed<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let value = self.0.to_value().map_err(S::Error::custom)?;
        guatiao_serde::Serializable::from(&value).serialize(serializer)
    }
}

impl<'de, T: FromValue> Deserialize<'de> for Typed<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = guatiao_serde::from_serde(deserializer).map_err(D::Error::custom)?;
        T::from_value(&value).map(Self).map_err(D::Error::custom)
    }
}

/// The settings of one provider or model, the members its kind's schema names: nothing in the host knows them beforehand, and the
/// schema checks them where they are read and written, so they are carried as they were written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Settings(pub serde_json::Map<String, serde_json::Value>);

impl core::ops::Deref for Settings {
    type Target = serde_json::Map<String, serde_json::Value>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<serde_json::Map<String, serde_json::Value>> for Settings {
    fn from(map: serde_json::Map<String, serde_json::Value>) -> Self {
        Self(map)
    }
}

impl Settings {
    /// The settings a request gave, each a guatiao value, as the JSON the config keeps; none for an absent member.
    ///
    /// # Errors
    ///
    /// The member that cannot be written as JSON.
    pub(crate) fn given(
        given: Option<&std::collections::BTreeMap<String, coqui_acp_api::guatiao::Value>>,
    ) -> Result<Self, (i32, String)> {
        let mut map = serde_json::Map::new();
        for (key, value) in given.into_iter().flatten() {
            let value = serde_json::to_value(guatiao_serde::Serializable::from(value))
                .map_err(|error| (super::BAD_PARAMS, format!("{key} cannot be read: {error}")))?;
            map.insert(key.clone(), value);
        }
        Ok(Self(map))
    }
}
