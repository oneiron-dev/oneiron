//! Versioned fingerprints for framed parts and canonical records (DESIGN.md 3.18).
//!
//! - The same parts under the same purpose give the same id on every machine.
//! - A purpose is declared by whoever uses it (a notion or a pack). This crate keeps no list of
//!   purposes; [`check_purposes_distinct`] is run when a build is put together (the Gate's `open`).
//! - An id made under an old rule version stays valid: the version is part of the id's bytes.
//! - A plain hash of bytes ([`file_hash`], [`FileHasher`]) stays plain BLAKE3: any tool can repeat it.
//! - A record has one canonical byte form ([`canonical_bytes`]); its id is [`Id::of_record`].

use serde::{Deserialize, Serialize};
use std::fmt;
mod reader;
mod record;
mod running;
pub use {reader::{CanonicalReadError, read_canonical}, record::{CanonicalBytesError, canonical_bytes, canonical_value_bytes}, running::{FileHasher, Fingerprinter}};

/// The version of the framing rule below. A new rule is added beside the old one, never in its place.
pub const RULE_VERSION: u8 = 1;

/// A purpose: what kind of thing an id names. Declared once by its owner, as a constant.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Purpose(&'static str);

impl Purpose {
    /// Declares a purpose. Fails at compile time (in a `const`) when the text is empty, longer
    /// than 64 bytes, or holds anything but `a-z`, `0-9`, `.`, `_`, `-`.
    pub const fn new(text: &'static str) -> Purpose {
        let b = text.as_bytes();
        assert!(!b.is_empty() && b.len() <= 64, "a purpose is 1 to 64 bytes");
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            assert!(
                c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.' || c == b'_' || c == b'-',
                "a purpose holds only a-z, 0-9, '.', '_' and '-'"
            );
            i += 1;
        }
        Purpose(text)
    }
    pub const fn as_str(&self) -> &'static str {
        self.0
    }
}

impl fmt::Debug for Purpose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Purpose({})", self.0)
    }
}

/// An id: the rule version and 32 bytes. The universal id of the core.
///
/// A notion wraps it for its own things with [`typed_id!`](crate::typed_id). A value that only *names* a thing of a
/// notion further down the order holds the plain `Id` ("an id is not a lean", step 2, 4.1).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id {
    rule: u8,
    bytes: [u8; 32],
}

impl Default for Id {
    /// A missing field defaults to a zero digest under the current rule, so it still round-trips.
    fn default() -> Self {
        Self {
            rule: RULE_VERSION,
            bytes: [0; 32],
        }
    }
}

impl Id {
    /// The id of `parts` under `purpose`, by the current rule.
    ///
    /// Framing (rule 1): `rule version (1 byte) | purpose length (u16 LE) | purpose | count of
    /// parts (u32 LE) | for each part: length (u64 LE) | bytes`, hashed with BLAKE3.
    /// Lengths are framed, so `["ab","c"]` and `["a","bc"]` never meet.
    pub fn of(purpose: Purpose, parts: &[&[u8]]) -> Id {
        Id::framed(purpose.0, parts)
    }

    /// The id of `parts` under a declared purpose given as a [`Name`](crate::register::Name):
    /// identical framing to [`Id::of`] when the name carries the same text as a [`Purpose`].
    pub fn of_named(purpose: &crate::register::Name, parts: &[&[u8]]) -> Id {
        Id::framed(purpose.as_str(), parts)
    }

    /// [`Id::of`] for parts that hold a secret (a key, a kept value): the same framing and the same digest
    /// bytes. The id is no secret. Every place of the hash that held bytes of the parts is overwritten before
    /// it is dropped, by writes the compiler may not remove (the hash crate's `zeroize` feature): the hasher,
    /// with its block buffer and its stack of chunk digests, and the output reader, which holds the last block
    /// once more. The digest is read through that reader: its first 32 bytes are the bytes `finalize` gives.
    /// What stays a best effort is what no crate reaches: a copy the compiler or the processor made on the way.
    ///
    /// LIMIT: the wipe reaches the hasher and the reader, not the hash crate's own intermediate outputs. For a
    /// framed input longer than one chunk of the hash (1,024 bytes) with bytes after its last full chunk, the
    /// crate's `final_output` (blake3 1.8.8) holds the last block of that tail (at most 64 bytes of the parts)
    /// in an output of its own and replaces it while it merges, with no wipe; that copy is inside the outside
    /// crate and is NOT overwritten here. A framed input within one chunk (a key of 32 bytes, a short kept
    /// value) never meets it: its one output becomes the reader, which is wiped.
    pub fn of_secret(purpose: Purpose, parts: &[&[u8]]) -> Id {
        let mut h = blake3::Hasher::new();
        Self::write_frame(&mut h, purpose.0, parts);
        let mut reader = h.finalize_xof();
        let mut bytes = [0u8; 32];
        reader.fill(&mut bytes);
        zeroize::Zeroize::zeroize(&mut reader);
        zeroize::Zeroize::zeroize(&mut h);
        Id { rule: RULE_VERSION, bytes }
    }

    fn framed(purpose: &str, parts: &[impl AsRef<[u8]>]) -> Id {
        let mut h = blake3::Hasher::new();
        Self::write_frame(&mut h, purpose, parts);
        Id { rule: RULE_VERSION, bytes: *h.finalize().as_bytes() }
    }

    fn write_frame(h: &mut blake3::Hasher, purpose: &str, parts: &[impl AsRef<[u8]>]) {
        h.update(&[RULE_VERSION]);
        h.update(&(purpose.len() as u16).to_le_bytes());
        h.update(purpose.as_bytes());
        h.update(&(parts.len() as u32).to_le_bytes());
        for part in parts {
            let p = part.as_ref();
            h.update(&(p.len() as u64).to_le_bytes());
            h.update(p);
        }
    }

    /// An id read back from stored bytes (33 bytes: the rule version, then the hash).
    pub fn from_stored(bytes: &[u8]) -> Option<Id> {
        let (&rule, digest) = bytes.split_first()?;
        if !(1..=RULE_VERSION).contains(&rule) {
            return None;
        }
        Some(Id { rule, bytes: digest.try_into().ok()? })
    }

    /// The stored form: 33 bytes, ordered the same way as the id.
    pub fn to_stored(&self) -> [u8; 33] {
        let mut out = [0u8; 33];
        out[0] = self.rule;
        out[1..].copy_from_slice(&self.bytes);
        out
    }

    pub fn rule(&self) -> u8 {
        self.rule
    }
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    /// Hex text of the full id (66 characters).
    pub fn to_hex(&self) -> String {
        crate::hex::encode(&self.to_stored())
    }

    /// Short text for logs and receipts shown to people (the first 6 bytes of the hash).
    pub fn short(&self) -> String {
        crate::hex::encode(&self.bytes[..6])
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id({})", self.short())
    }
}
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.short())
    }
}

/// A plain BLAKE3 hash of bytes, with no framing: for a file's content, so that any outside tool
/// can repeat it (DESIGN.md 3.18, N124).
pub fn file_hash(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

/// A purpose that was declared twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurposeDeclaredTwice {
    pub purpose: &'static str,
    pub first_owner: String,
    pub second_owner: String,
}

/// Checks that no purpose is declared by two owners. Run when a build is put together.
/// `declared` is `(owner, purpose)`.
pub fn check_purposes_distinct(declared: &[(&str, Purpose)]) -> Result<(), PurposeDeclaredTwice> {
    let mut seen: std::collections::BTreeMap<&'static str, &str> = std::collections::BTreeMap::new();
    for (owner, p) in declared {
        if let Some(first) = seen.insert(p.0, owner) {
            return Err(PurposeDeclaredTwice {
                purpose: p.0,
                first_owner: first.to_string(),
                second_owner: owner.to_string(),
            });
        }
    }
    Ok(())
}

/// Declares an id type of a notion: a newtype over [`Id`] with one purpose.
///
/// ```
/// core_base::typed_id!(
///     /// A thing of mine.
///     pub ThingId, "example.thing"
/// );
/// let a = ThingId::of(&[b"x"]);
/// assert_eq!(a, ThingId::of(&[b"x"]));
/// assert_eq!(ThingId::PURPOSE.as_str(), "example.thing");
/// ```
#[macro_export]
macro_rules! typed_id {
    ($(#[$meta:meta])* $vis:vis $name:ident, $purpose:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, ::serde::Serialize, ::serde::Deserialize)]
        $vis struct $name(pub $crate::Id);
        impl $name {
            pub const PURPOSE: $crate::Purpose = $crate::Purpose::new($purpose);
            /// The id of these parts under this type's purpose.
            pub fn of(parts: &[&[u8]]) -> Self { $name($crate::Id::of(Self::PURPOSE, parts)) }
            pub fn id(&self) -> $crate::Id { self.0 }
        }
        impl ::std::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0.short())
            }
        }
        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                ::std::fmt::Display::fmt(&self.0, f)
            }
        }
        impl From<$name> for $crate::Id { fn from(v: $name) -> $crate::Id { v.0 } }
    };
}

/// The stored form of an id, and so of every typed id, which is a newtype over it: ONE binary of 33 bytes (the
/// rule byte, then the hash) in a binary form, the lowercase hex text of 66 characters in a form people read.
impl Serialize for Id {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() { to.serialize_str(&self.to_hex()) } else { to.serialize_bytes(&self.to_stored()) }
    }
}

/// Reads the binary, the hex text and, for bytes written before the id had a form of its own, a list of 33
/// numbers. Nothing else is an id, and 33 bytes of a rule this build does not know are none either.
impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Id, D::Error> {
        struct StoredId;
        impl<'de> serde::de::Visitor<'de> for StoredId {
            type Value = Id;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an id: one binary of 33 bytes of a known rule, or its lowercase hex text of 66 characters")
            }
            fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<Id, E> {
                Id::from_stored(bytes).ok_or_else(|| E::invalid_value(serde::de::Unexpected::Bytes(bytes), &self))
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Id, E> {
                let stored = crate::hex::decode::<33>(text);
                stored.and_then(|bytes| Id::from_stored(&bytes)).ok_or_else(|| E::invalid_value(serde::de::Unexpected::Str(text), &self))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut list: A) -> Result<Id, A::Error> {
                let mut bytes = Vec::with_capacity(33);
                while let Some(byte) = list.next_element::<u8>()? {
                    if bytes.len() == 33 {
                        return Err(serde::de::Error::invalid_length(34, &self));
                    }
                    bytes.push(byte);
                }
                self.visit_bytes(&bytes)
            }
        }
        // A form people read describes itself (text or a list); a binary form is asked for the binary.
        if from.is_human_readable() { from.deserialize_any(StoredId) } else { from.deserialize_bytes(StoredId) }
    }
}

impl Id {
    /// The id of a typed value: one part, its [`canonical_bytes`]. Equals
    /// `Id::of(purpose, &[&canonical_bytes(record)?])`.
    ///
    /// A value that is stored, signed or sent as encoded bytes is fingerprinted from those bytes
    /// with [`Id::of`]; it is not encoded a second time. A longer layout (a list, an optional
    /// field, a record among other parts) is written with a [`Fingerprinter`].
    ///
    /// # Errors
    /// [`CanonicalBytesError`] when the value has no canonical bytes.
    pub fn of_record<T: Serialize + ?Sized>(purpose: Purpose, record: &T) -> Result<Id, CanonicalBytesError> {
        Ok(Id::of(purpose, &[&canonical_bytes(record)?]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Purpose = Purpose::new("test.thing");
    const Q: Purpose = Purpose::new("test.other");

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn purpose_separates(bytes in any::<Vec<u8>>()) {
            prop_assert_ne!(Id::of(P, &[&bytes]), Id::of(Q, &[&bytes]));
        }

        #[test]
        fn framing_keeps_parts_apart(bytes in prop::collection::vec(any::<u8>(), 1..256)) {
            let joined = Id::of(P, &[&bytes]);
            let before = Id::of(P, &[b"", &bytes]);
            prop_assert_ne!(joined, before);
            prop_assert_ne!(before, Id::of(P, &[&bytes[..1], &bytes[1..]]));
        }

        #[test]
        fn same_parts_same_id(parts in prop::collection::vec(any::<Vec<u8>>(), 0..8)) {
            let mut running = Fingerprinter::new(P);
            for part in &parts {
                running.part(part);
            }
            let parts: Vec<_> = parts.iter().map(Vec::as_slice).collect();
            prop_assert_eq!(running.finish(), Id::of(P, &parts));
            prop_assert_eq!(Id::of_secret(P, &parts), running.finish());
        }
    }

    #[test]
    fn stored_form_round_trips_and_orders() {
        let a = Id::of(P, &[b"a"]);
        assert_eq!(Id::from_stored(&a.to_stored()), Some(a));
        assert_eq!(Id::from_stored(&[0u8; 33]), None);
        assert_eq!(Id::from_stored(&[1u8; 5]), None);
    }

    #[test]
    fn a_purpose_declared_twice_is_refused() {
        let err = check_purposes_distinct(&[("vault", P), ("mail", Q), ("gpu", P)]).unwrap_err();
        assert_eq!(err.purpose, "test.thing");
        assert_eq!((err.first_owner.as_str(), err.second_owner.as_str()), ("vault", "gpu"));
        assert!(check_purposes_distinct(&[("vault", P), ("mail", Q)]).is_ok());
    }

    #[test]
    fn file_hash_is_plain_blake3() {
        assert_eq!(file_hash(b"abc"), *blake3::hash(b"abc").as_bytes());
    }

    #[test]
    fn of_named_matches_of_for_the_same_purpose_text() {
        let named = crate::register::Name::new("test.thing");
        assert_eq!(Id::of_named(&named, &[b"a", b"bc"]), Id::of(P, &[b"a", b"bc"]));
    }
}
