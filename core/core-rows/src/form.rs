//! The stored form of a value, version 1: one version byte, then the canonical record bytes of `core-base`.
//!
//! A declaration and a row are written with [`encode`] and read with [`decode`]. The bytes name every field, so a
//! type that gains a field still reads the bytes written before it, and writes them again unchanged, when the new
//! field carries `#[serde(default, skip_serializing_if = ...)]`. A pin is the id of the stored bytes
//! ([`pin_of_stored`]), never of a value read back and written again.
//!
//! An id writes itself as one binary of 33 bytes (`core-base`). The adapters ([`bytes32`], [`bytes`]) write a hash
//! and a run of bytes as one binary each; a derive alone writes them as a list of numbers.

use core_base::fingerprint::{CanonicalReadError, Id, Purpose, canonical_bytes, read_canonical};
use serde::de::{DeserializeOwned, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserializer, Serialize, Serializer};
use std::fmt;
use std::marker::PhantomData;

// CHOICE[T16]: a stored declaration and a stored row are one version byte and core-base's canonical record bytes; fields are named, so a defaulted new field keeps old bytes and old pins.
/// The version of the stored form written by [`encode`]. A later form gets the next number and is read beside this one.
pub const FORM_V1: u8 = 1;

/// Why bytes are not a stored value of this build, or why a value has no stored form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormError {
    /// No bytes at all.
    Empty,
    /// The first byte is the version of a form this build does not read.
    OtherVersion(u8),
    /// The bytes after the version do not read as the type asked for.
    Unreadable(String),
    /// The bytes read, and are not the one way this value is written.
    NotCanonical,
    /// The value has no canonical bytes (its `Serialize` failed, or a map holds a key twice).
    NoCanonicalBytes(String),
}

impl fmt::Display for FormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormError::Empty => f.write_str("stored form: no bytes"),
            FormError::OtherVersion(v) => write!(f, "stored form: version {v} is not read by this build"),
            FormError::Unreadable(why) => write!(f, "stored form: the bytes do not read: {why}"),
            FormError::NotCanonical => f.write_str("stored form: the bytes are not the canonical form of what they hold"),
            FormError::NoCanonicalBytes(why) => write!(f, "stored form: the value has no canonical bytes: {why}"),
        }
    }
}

impl std::error::Error for FormError {}

/// The stored bytes of a value: [`FORM_V1`], then its canonical record bytes.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, FormError> {
    let record = canonical_bytes(value).map_err(|e| FormError::NoCanonicalBytes(e.to_string()))?;
    let mut stored = Vec::with_capacity(record.len() + 1);
    stored.push(FORM_V1);
    stored.extend_from_slice(&record);
    Ok(stored)
}

/// Reads stored bytes back, through the strict reader of `core-base`. Only bytes that are exactly what [`encode`]
/// writes for the value they hold are taken: one value, one run of bytes, one pin.
pub fn decode<T: Serialize + DeserializeOwned>(stored: &[u8]) -> Result<T, FormError> {
    read_canonical(record_of(stored)?).map_err(|refused| match refused {
        CanonicalReadError::Unreadable(why) => FormError::Unreadable(why),
        CanonicalReadError::NotCanonical => FormError::NotCanonical,
    })
}

/// The record's bytes behind the version byte, when this build reads that version.
fn record_of(stored: &[u8]) -> Result<&[u8], FormError> {
    let (version, record) = stored.split_first().ok_or(FormError::Empty)?;
    if *version != FORM_V1 {
        return Err(FormError::OtherVersion(*version));
    }
    Ok(record)
}

/// The value one field of a stored record holds, by the field's name: for a reader who is told
/// the name and holds no type of the whole record. The other fields are passed over, so nothing
/// says here that the whole record is canonical, though trailing bytes and a repeated field are
/// refused.
pub fn field<T: DeserializeOwned>(stored: &[u8], name: &str) -> Result<T, FormError> {
    struct Named<'a, T>(&'a str, PhantomData<T>);
    impl<'de, T: DeserializeOwned> Visitor<'de> for Named<'_, T> {
        type Value = T;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a record with a field {}", self.0)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<T, A::Error> {
            let mut found = None;
            while let Some(key) = fields.next_key::<String>()? {
                if key == self.0 {
                    if found.is_some() {
                        return Err(A::Error::custom(format_args!(
                            "duplicate field {}",
                            self.0
                        )));
                    }
                    found = Some(fields.next_value()?);
                } else {
                    fields.next_value::<IgnoredAny>()?;
                }
            }
            found.ok_or_else(|| A::Error::custom(format_args!("no field {}", self.0)))
        }
    }
    let bytes = record_of(stored)?;
    let mut record = rmp_serde::Deserializer::new(std::io::Cursor::new(bytes));
    let value = record
        .deserialize_map(Named(name, PhantomData))
        .map_err(|why: rmp_serde::decode::Error| FormError::Unreadable(why.to_string()))?;
    if record.position() as usize != bytes.len() {
        return Err(FormError::NotCanonical);
    }
    Ok(value)
}

/// The pin of stored bytes: their id under the purpose of what they are. Made from the bytes as stored.
pub fn pin_of_stored(purpose: Purpose, stored: &[u8]) -> Id {
    Id::of(purpose, &[stored])
}

struct FixedBytes<const N: usize>;

impl<'de, const N: usize> Visitor<'de> for FixedBytes<N> {
    type Value = [u8; N];
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "one binary of {N} bytes")
    }
    fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<[u8; N], E> {
        bytes.try_into().map_err(|_| E::invalid_length(bytes.len(), &self))
    }
    /// A format with no binary (JSON, in an archive's open form) writes the bytes as a list of numbers.
    fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<[u8; N], A::Error> {
        let bytes = bytes_of_list(list)?;
        self.visit_bytes(&bytes)
    }
}

fn bytes_of_list<'de, A: SeqAccess<'de>>(mut list: A) -> Result<Vec<u8>, A::Error> {
    let mut bytes = Vec::with_capacity(list.size_hint().unwrap_or(0).min(4096));
    while let Some(byte) = list.next_element::<u8>()? {
        bytes.push(byte);
    }
    Ok(bytes)
}

// CHOICE[T16-id]: in a stored form an id is one binary of 33 bytes (the rule byte, then the hash), written by `Id` itself in `core-base`; a hash is one binary of 32.
/// A plain hash as one binary of 32 bytes. Use as `#[serde(with = "core_rows::form::bytes32")]`.
pub mod bytes32 {
    use super::*;
    pub fn serialize<S: Serializer>(hash: &[u8; 32], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_bytes(hash)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<[u8; 32], D::Error> {
        from.deserialize_bytes(FixedBytes::<32>)
    }
}

/// A run of bytes as one binary. Use as `#[serde(with = "core_rows::form::bytes")]`.
pub mod bytes {
    use super::*;
    struct AnyBytes;
    impl<'de> Visitor<'de> for AnyBytes {
        type Value = Vec<u8>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("one binary")
        }
        fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<Vec<u8>, E> {
            Ok(bytes.to_vec())
        }
        fn visit_byte_buf<E: serde::de::Error>(self, bytes: Vec<u8>) -> Result<Vec<u8>, E> {
            Ok(bytes)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<Vec<u8>, A::Error> {
            bytes_of_list(list)
        }
    }
    pub fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_bytes(bytes)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
        from.deserialize_byte_buf(AnyBytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct NoteV1 {
        title: String,
        words: u32,
    }

    const PIN: Purpose = Purpose::new("test.rows.form");

    #[test]
    fn t16_only_the_one_way_of_writing_a_value_is_read() {
        let stored = encode(&NoteV1 { title: "tea".into(), words: 3 }).unwrap();
        assert_eq!(stored[0], FORM_V1);
        assert_eq!(decode::<NoteV1>(&stored), Ok(NoteV1 { title: "tea".into(), words: 3 }));
        assert_eq!(decode::<NoteV1>(&[]), Err(FormError::Empty));
        assert_eq!(decode::<NoteV1>(&[2, 0x80]), Err(FormError::OtherVersion(2)));
        let mut trailing = stored.clone();
        trailing.push(0xc0);
        assert_eq!(decode::<NoteV1>(&trailing), Err(FormError::NotCanonical));
        // The same two fields, the keys in the other order: named MessagePack that reads, and is not canonical.
        let other_order = [&[FORM_V1, 0x82, 0xa5][..], b"words", &[0x03, 0xa5], b"title", &[0xa3], b"tea"].concat();
        assert_eq!(decode::<NoteV1>(&other_order), Err(FormError::NotCanonical));
        assert!(matches!(decode::<NoteV1>(&[FORM_V1, 0x01]), Err(FormError::Unreadable(_))));
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Held {
        id: Id,
        #[serde(with = "bytes32")]
        hash: [u8; 32],
        #[serde(with = "bytes")]
        body: Vec<u8>,
    }

    #[test]
    fn t16_an_id_a_hash_and_a_body_are_one_binary_each_in_both_encodings() {
        let held = Held { id: Id::of(PIN, &[b"a"]), hash: [0xfe; 32], body: vec![0xff; 40] };
        let stored = encode(&held).unwrap();
        // version, map of 3, then per field: a short key, a bin8 header of 2 bytes, the bytes.
        assert_eq!(stored.len(), 2 + (5 + 2 + 40) + (5 + 2 + 32) + (3 + 2 + 33));
        assert_eq!(decode::<Held>(&stored), Ok(held));
        let held = Held { id: Id::of(PIN, &[b"a"]), hash: [0xfe; 32], body: vec![0xff; 40] };
        let positional = postcard::to_allocvec(&held).unwrap();
        assert_eq!(postcard::from_bytes::<Held>(&positional), Ok(held));
    }

    #[test]
    fn field_reads_named_member_and_refuses_missing_wrong_type_duplicate_or_trailing() {
        let stored = encode(&NoteV1 {
            title: "tea".into(),
            words: 3,
        })
        .unwrap();
        assert_eq!(field::<String>(&stored, "title"), Ok("tea".to_string()));
        assert_eq!(field::<u32>(&stored, "words"), Ok(3));
        assert!(matches!(field::<u32>(&stored, "absent"), Err(FormError::Unreadable(_))));
        assert!(matches!(field::<u32>(&stored, "title"), Err(FormError::Unreadable(_))));
        assert_eq!(field::<u32>(&[], "words"), Err(FormError::Empty));
        assert_eq!(field::<u32>(&[2, 0x80], "words"), Err(FormError::OtherVersion(2)));
        let mut trailing = stored.clone();
        trailing.push(0xc0);
        assert_eq!(field::<u32>(&trailing, "words"), Err(FormError::NotCanonical));
        let dup = [&[FORM_V1, 0x82, 0xa5][..], b"words", &[0x01, 0xa5], b"words", &[0x02]].concat();
        assert!(matches!(field::<u32>(&dup, "words"), Err(FormError::Unreadable(_))));
    }
}
