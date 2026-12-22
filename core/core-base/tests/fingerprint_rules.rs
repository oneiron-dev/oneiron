// PORTED FROM crates/oneiron-fingerprint/tests/fingerprint_rules.rs @ fc850abbb26
//! The rules of the fingerprint door, checked against hand-written transcripts and pinned
//! bytes: (a) the framing laws of rule 1, (b) the canonical record form.
//!
//! Not here: the old suite's legacy recipes (the reader of old digests is the import crate's) and
//! its central list of purposes (each notion and pack declares its own).

use core_base::fingerprint::{
    CanonicalReadError, Id, Purpose, RULE_VERSION, canonical_bytes, file_hash, read_canonical,
};
use serde::ser::{Serializer};
use std::io::Write as _;

const ALPHA: Purpose = Purpose::new("testing.alpha.v1");
const BETA: Purpose = Purpose::new("testing.beta.v1");

fn as_slices(parts: &[Vec<u8>]) -> Vec<&[u8]> {
    parts.iter().map(Vec::as_slice).collect()
}

// (a) The framing laws.

/// The pinned examples of rule 1: the bytes every build must reproduce. They were taken from the
/// trial core as built, so an id that a crate above already makes keeps its bytes.
#[test]
fn rule_1_reproduces_its_pinned_examples() {
    let long = vec![7_u8; 4096];
    let pinned: [(Purpose, &[&[u8]], &str); 6] = [
        (ALPHA, &[], "01093487513a004aa6b153ac2528e14d6906c9ee2e80dda7281ef22f8658cead6a"),
        (ALPHA, &[b""], "01c8c6c12ef18c189796ba7396dbb20ec2f2b4529c1c10bdfc54606b63caa67533"),
        (ALPHA, &[b"ab"], "0122090eea05a82b760c3f257dc773a2ae5f3e8f8fe492774a2ddd6aadf071556b"),
        (ALPHA, &[b"a", b"b"], "0160b56314c25bac5a0729d40de9555deaf4ea13cc35fd5a09342757ccee4fcdd7"),
        (BETA, &[b"ab"], "01ff08d28bec407fe98930fbb9fbac6fae83584d5cdc451aca2e1fc5a2adf3cf2f"),
        (ALPHA, &[&long], "0176986e36841be1ae20aa177d0eae2785cd56cb728d2a5c52473b445b7ba5373f"),
    ];
    for (purpose, parts, hex) in pinned {
        assert_eq!(Id::of(purpose, parts).to_hex(), hex, "{purpose:?} {} parts", parts.len());
    }
    assert_eq!(
        core_base::hex::encode(&file_hash(b"abc")),
        "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
    );
    assert_eq!(
        core_base::hex::encode(&file_hash(b"")),
        "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
    );
}

// (b) The canonical record form.

/// A byte string serialized as bytes, not as a sequence of numbers.
struct Bytes(&'static [u8]);

impl serde::Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}

/// A MessagePack value read from its bytes, as a site that holds an `rmpv::Value` has it.
fn read_value(bytes: &[u8]) -> rmpv::Value {
    rmpv::decode::read_value(&mut &bytes[..]).expect("decodes")
}

// T16: one new field on a declared type must not change the bytes of any other value.

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
struct DeclaredV1 {
    name: String,
    size: u32,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
struct DeclaredV2 {
    name: String,
    size: u32,
    /// The new field: left out of the bytes when it is not set, read as `None` when it is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[test]
fn a_new_optional_field_keeps_the_old_bytes_and_the_old_id() {
    let old = DeclaredV1 { name: "inbox".to_owned(), size: 3 };
    let new_unset = DeclaredV2 { name: "inbox".to_owned(), size: 3, note: None };
    let old_bytes = canonical_bytes(&old).expect("encodes");
    // The bytes name their fields, so the old bytes are the new type's bytes while the field is unset,
    assert_eq!(old_bytes, canonical_bytes(&new_unset).expect("encodes"));
    assert_eq!(Id::of_record(ALPHA, &old), Id::of_record(ALPHA, &new_unset));
    // the new type reads the old bytes,
    assert_eq!(rmp_serde::from_slice::<DeclaredV2>(&old_bytes).expect("reads the old bytes"), new_unset);
    // and a value that differs has other bytes and another id.
    let new_set = DeclaredV2 { name: "inbox".to_owned(), size: 3, note: Some("x".to_owned()) };
    assert_ne!(old_bytes, canonical_bytes(&new_set).expect("encodes"));
    assert_ne!(Id::of_record(ALPHA, &old), Id::of_record(ALPHA, &new_set));
    let resized = DeclaredV1 { name: "inbox".to_owned(), size: 4 };
    assert_ne!(Id::of_record(ALPHA, &old), Id::of_record(ALPHA, &resized));
}

// The id's stored form: one binary of 33 bytes; its hex text where people read.

core_base::typed_id!(
    /// A typed id for the rules of the stored form.
    ThingId, "testing.thing.v1"
);

/// An id read from MessagePack bytes, by a reader of a binary form or of a form people read.
fn read_id(bytes: &[u8], for_people: bool) -> Option<Id> {
    use serde::Deserialize as _;
    if for_people {
        Id::deserialize(&mut rmp_serde::Deserializer::new(bytes).with_human_readable()).ok()
    } else {
        rmp_serde::from_slice(bytes).ok()
    }
}

#[derive(serde::Serialize)]
struct IdAsTheDeriveWroteIt {
    rule: u8,
    bytes: [u8; 32],
}

#[test]
fn the_id_reader_takes_the_binary_the_hex_text_and_33_numbers_and_nothing_else() {
    let id = Id::of(ALPHA, &[b"read"]);
    let stored = id.to_stored();
    let binary = |bytes: &[u8]| [&[0xc4, bytes.len() as u8][..], bytes].concat();
    let text = |hex: &str| rmp_serde::to_vec(hex).expect("encodes");
    let numbers = |bytes: &[u8]| rmp_serde::to_vec(&bytes.to_vec()).expect("encodes");
    let derived = IdAsTheDeriveWroteIt { rule: 1, bytes: *id.as_bytes() };
    let mut rule_0 = stored;
    rule_0[0] = 0;
    let mut rule_unknown = stored;
    rule_unknown[0] = RULE_VERSION + 1;
    for for_people in [false, true] {
        assert_eq!(read_id(&binary(&stored), for_people), Some(id));
        assert_eq!(read_id(&text(&id.to_hex()), for_people), Some(id));
        assert_eq!(read_id(&numbers(&stored), for_people), Some(id), "bytes written before the id had its own form");
        // Nothing else: the derive's map and its list, a wrong length, an unknown rule, another case.
        assert_eq!(read_id(&rmp_serde::to_vec_named(&derived).expect("encodes"), for_people), None);
        assert_eq!(read_id(&rmp_serde::to_vec(&derived).expect("encodes"), for_people), None);
        assert_eq!(read_id(&binary(&stored[..32]), for_people), None);
        assert_eq!(read_id(&numbers(&[&stored[..], &[7]].concat()), for_people), None);
        assert_eq!(read_id(&numbers(&stored[..32]), for_people), None);
        assert_eq!(read_id(&binary(&rule_0), for_people), None);
        assert_eq!(read_id(&binary(&rule_unknown), for_people), None);
        assert_eq!(read_id(&text(&id.to_hex().to_uppercase().replace('X', "x")), for_people), None);
        assert_eq!(read_id(&text(&id.to_hex()[2..]), for_people), None);
    }
    // The strict reader takes one of the three: the binary, which is what is written.
    assert_eq!(read_canonical::<Id>(&numbers(&stored)), Err(CanonicalReadError::NotCanonical));
    assert_eq!(read_canonical::<Id>(&text(&id.to_hex())), Err(CanonicalReadError::NotCanonical));
}

// The strict reader: only the one way a value is written is read.
