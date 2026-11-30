//! The stored form of a value, version 1: one version byte, then the canonical record bytes of `core-base`.
//!
//! A declaration and a row are written with [`encode`] and read with [`decode`]. The bytes name every field, so a
//! type that gains a field still reads the bytes written before it, and writes them again unchanged, when the new
//! field carries `#[serde(default, skip_serializing_if = ...)]`. A pin is the id of the stored bytes
//! ([`pin_of_stored`]), never of a value read back and written again.
//!
//! The adapters ([`id33`], [`bytes32`], [`bytes`]) write an id, a hash and a run of bytes as one binary each; a
//! derive alone writes them as a list of numbers.

use core_base::fingerprint::{Id, Purpose, canonical_bytes};
use serde::de::{DeserializeOwned, Error as _, SeqAccess, Visitor};
use serde::{Deserializer, Serialize, Serializer};
use std::fmt;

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

/// Reads stored bytes back. Only bytes that are exactly what [`encode`] writes for the value they hold are taken:
/// one value, one run of bytes, one pin.
// TRIAL[seam-T16-reader]: strict by writing again and comparing; a strict reader of the canonical bytes belongs in core-base beside `canonical_bytes` (its note B01-6), and this function then calls it.
pub fn decode<T: Serialize + DeserializeOwned>(stored: &[u8]) -> Result<T, FormError> {
    let (version, record) = stored.split_first().ok_or(FormError::Empty)?;
    if *version != FORM_V1 {
        return Err(FormError::OtherVersion(*version));
    }
    let value: T = rmp_serde::from_slice(record).map_err(|e| FormError::Unreadable(e.to_string()))?;
    if encode(&value)? != stored {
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

// CHOICE[T16-id]: in a stored form an id is one binary of 33 bytes (the rule byte, then the hash), not the derive's map of 34 numbers; a hash is one binary of 32.
/// An [`Id`] as one binary of 33 bytes, its `to_stored` form. Use as `#[serde(with = "core_rows::form::id33")]`.
pub mod id33 {
    use super::*;
    pub fn serialize<S: Serializer>(id: &Id, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_bytes(&id.to_stored())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Id, D::Error> {
        let stored = from.deserialize_bytes(FixedBytes::<33>)?;
        Id::from_stored(&stored).ok_or_else(|| D::Error::custom("33 bytes that are no id of a known rule"))
    }
}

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

    /// The same type after it gained one optional field, written the way the rule asks.
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct NoteV1WithLanguage {
        title: String,
        words: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    }

    const PIN: Purpose = Purpose::new("test.rows.form");

    #[test]
    fn t16_a_defaulted_new_field_reads_the_old_bytes_and_keeps_the_old_pin() {
        let old = encode(&NoteV1 { title: "tea".into(), words: 3 }).unwrap();
        let read: NoteV1WithLanguage = decode(&old).expect("the type with the new field reads the old bytes");
        assert_eq!(read, NoteV1WithLanguage { title: "tea".into(), words: 3, language: None });
        assert_eq!(encode(&read).unwrap(), old, "written again, the bytes are the old ones");
        assert_eq!(pin_of_stored(PIN, &encode(&read).unwrap()), pin_of_stored(PIN, &old));
        let changed = encode(&NoteV1WithLanguage { language: Some("ja".into()), ..read }).unwrap();
        assert_ne!(pin_of_stored(PIN, &changed), pin_of_stored(PIN, &old), "a value that says more has another pin");
    }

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
        #[serde(with = "id33")]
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
}
