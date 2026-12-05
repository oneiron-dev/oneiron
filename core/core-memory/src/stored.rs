//! THE writer and THE reader of a row body of Memory. Every body this crate writes goes through
//! [`draft`] and every body it reads through [`Body::body`], so how Memory's rows are encoded is
//! decided in this file and nowhere else. A crate that must read a body of Memory (the Gate's
//! view and commit check, Replica, People) calls [`Body::body`] and decodes nothing by hand.

use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::{Draft, Row, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

// TRIAL[seam-T16]: positional until every decoder of a Memory body outside this crate calls `Body::body` (NOTES.md, cw-10); then `bytes` becomes `core_rows::form::encode` and `body` `Row::read_in_form`, here alone.
/// The stored bytes of a body.
pub fn bytes<T: Serialize>(body: &T) -> Vec<u8> {
    postcard::to_allocvec(body).expect("a row body of Memory is plain data")
}

/// The value the stored bytes of a body read as, WHOLE: the bytes are the one form of that value (written again by
/// [`bytes`], they are the same bytes), never a prefix of a longer body or the fields of another form. For a reader
/// that holds a body's bytes and no row (the Gate's commit check reads the writer a draft names).
pub fn read_whole<T: Serialize + DeserializeOwned>(body: &[u8]) -> Option<T> {
    let value: T = postcard::from_bytes(body).ok()?;
    (postcard::to_allocvec(&value).ok()? == body).then_some(value)
}

/// A draft of a row of Memory (public for a test outside this crate that makes one by hand).
pub fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, body: &T) -> Draft {
    Draft::of(key, kind, place, body)
}

/// The reader of a row's body.
pub trait Body {
    /// The body as a `T`; `None` when it does not read as one (the emptied body of an erase that
    /// has begun reads as none). `T` is `Serialize` too: the strict reader of the stored form
    /// writes the value again to prove the bytes are its one form.
    fn body<T: Serialize + DeserializeOwned>(&self) -> Option<T>;
}

impl Body for Row {
    fn body<T: Serialize + DeserializeOwned>(&self) -> Option<T> {
        self.read::<T>()
    }
}
