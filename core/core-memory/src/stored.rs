//! Positional postcard bodies shared by Memory, the Gate and Replica.
//! Use [`read_whole`] when a draft must match the canonical bytes of its type.

use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::{Draft, Row, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

// TRIAL[seam-T16], TRIAL[cw-c-layout-1]: postcard has no field names. Legacy
// bodies end before the last field. Preserve the old default on a missing or
// unreadable tail. Only use this for a trailing field added to a stored form.
pub(crate) fn legacy_tail<'de, D, T>(reader: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de> + Default,
{
    Ok(T::deserialize(reader).unwrap_or_default())
}

/// Encode the body for storage.
pub fn bytes<T: Serialize>(body: &T) -> Vec<u8> {
    postcard::to_allocvec(body).expect("a row body of Memory is plain data")
}

/// Reject noncanonical encodings and a valid prefix with trailing bytes.
pub fn read_whole<T: Serialize + DeserializeOwned>(body: &[u8]) -> Option<T> {
    let value: T = postcard::from_bytes(body).ok()?;
    (postcard::to_allocvec(&value).ok()? == body).then_some(value)
}

/// Make a draft with the same encoding as [`bytes`].
pub fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, body: &T) -> Draft {
    Draft::of(key, kind, place, body)
}

/// The reader of a row's body.
pub trait Body {
    /// Read through the Store's positional decoder. An emptied body returns
    /// `None`. Use [`read_whole`] for a strict canonical check.
    fn body<T: Serialize + DeserializeOwned>(&self) -> Option<T>;
}

impl Body for Row {
    fn body<T: Serialize + DeserializeOwned>(&self) -> Option<T> {
        self.read::<T>()
    }
}
