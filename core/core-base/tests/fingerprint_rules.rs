// PORTED FROM crates/oneiron-fingerprint/tests/fingerprint_rules.rs @ fc850abbb26
//! The rules of the fingerprint door, checked against hand-written transcripts and pinned
//! bytes: (a) the framing laws of rule 1, (b) the canonical record form.
//!
//! Not here: the old suite's legacy recipes (the reader of old digests is the import crate's) and
//! its central list of purposes (each notion and pack declares its own).

use core_base::fingerprint::{
    CanonicalBytesError, CanonicalReadError, FileHasher, Fingerprinter, Id, Purpose, RULE_VERSION, canonical_bytes,
    canonical_value_bytes, file_hash, read_canonical,
};
use serde::ser::{SerializeMap, Serializer};
use std::collections::BTreeMap;
use std::io::Write as _;

const ALPHA: Purpose = Purpose::new("testing.alpha.v1");
const BETA: Purpose = Purpose::new("testing.beta.v1");

/// Part lists with the edge rows: no parts, empty parts, NULs, a long part, and two
/// lists whose concatenations are equal.
fn part_lists() -> Vec<Vec<Vec<u8>>> {
    vec![
        vec![],
        vec![vec![]],
        vec![vec![], vec![]],
        vec![b"a".to_vec()],
        vec![b"ab".to_vec()],
        vec![b"a".to_vec(), b"b".to_vec()],
        vec![b"ab".to_vec(), Vec::new()],
        vec![Vec::new(), b"ab".to_vec()],
        vec![vec![0; 32], vec![0xff; 16]],
        vec![b"a\0b".to_vec(), "\u{00e9}\u{6f22}".as_bytes().to_vec()],
        vec![u64::MAX.to_le_bytes().to_vec()],
        vec![vec![7; 4096]],
        (0..10_u8).map(|n| vec![n; usize::from(n)]).collect(),
    ]
}

/// Rule 1 by hand: the rule version, the purpose under its u16-LE length, the count of parts as a
/// u32-LE, each part as a u64-LE length and its bytes; plain BLAKE3 over all of it.
fn rule_1_by_hand(purpose: &str, parts: &[Vec<u8>]) -> [u8; 32] {
    let mut transcript = vec![1_u8];
    transcript.extend_from_slice(&(purpose.len() as u16).to_le_bytes());
    transcript.extend_from_slice(purpose.as_bytes());
    transcript.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    for part in parts {
        transcript.extend_from_slice(&(part.len() as u64).to_le_bytes());
        transcript.extend_from_slice(part);
    }
    *blake3::hash(&transcript).as_bytes()
}

fn as_slices(parts: &[Vec<u8>]) -> Vec<&[u8]> {
    parts.iter().map(Vec::as_slice).collect()
}

// (a) The framing laws.

#[test]
fn of_equals_a_fingerprinter_with_one_part_per_element() {
    for purpose in [ALPHA, BETA] {
        for parts in part_lists() {
            let slices = as_slices(&parts);
            let mut fingerprinter = Fingerprinter::new(purpose);
            for part in &slices {
                fingerprinter.part(part);
            }
            assert_eq!(Id::of(purpose, &slices), fingerprinter.finish());
        }
    }
}

#[test]
fn of_is_rule_1_by_hand() {
    assert_eq!(RULE_VERSION, 1, "a new rule is added beside rule 1, with its own transcript and pins");
    for purpose in [ALPHA, BETA] {
        for parts in part_lists() {
            let id = Id::of(purpose, &as_slices(&parts));
            assert_eq!(id.rule(), 1);
            assert_eq!(id.as_bytes(), &rule_1_by_hand(purpose.as_str(), &parts));
        }
    }
}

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

#[test]
fn framing_keeps_part_boundaries_and_purposes_apart() {
    let ab = Id::of(ALPHA, &[b"ab"]);
    let a_b = Id::of(ALPHA, &[b"a", b"b"]);
    let ab_empty = Id::of(ALPHA, &[b"ab", b""]);
    assert_ne!(ab, a_b);
    assert_ne!(ab, ab_empty);
    assert_ne!(Id::of(ALPHA, &[]), Id::of(ALPHA, &[b""]));
    assert_ne!(ab, Id::of(BETA, &[b"ab"]));
}

#[test]
fn number_and_flag_are_framed_parts() {
    let mut numbered = Fingerprinter::new(ALPHA);
    numbered.u64(u64::MAX).u64(0).flag(true).flag(false);
    let by_parts = Id::of(ALPHA, &[&u64::MAX.to_le_bytes(), &0_u64.to_le_bytes(), &[1], &[0]]);
    assert_eq!(numbered.finish(), by_parts);
    // The low byte first: a number that reads differently from its two ends.
    let mut ordered = Fingerprinter::new(ALPHA);
    ordered.u64(0x0102_0304_0506_0708);
    assert_eq!(ordered.finish(), Id::of(ALPHA, &[&[8, 7, 6, 5, 4, 3, 2, 1]]));
}

#[test]
fn id_accessors_agree() {
    let id = Id::of(ALPHA, &[b"accessors"]);
    let stored = id.to_stored();
    assert_eq!(stored[0], id.rule());
    assert_eq!(&stored[1..], id.as_bytes());
    assert_eq!(Id::from_stored(&stored), Some(id));
    let hex: String = stored.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(id.to_hex(), hex);
    assert_eq!(id.short(), hex[2..14]);
    assert_eq!(format!("{id}"), id.short());
    assert_eq!(format!("{id:?}"), format!("Id({})", id.short()));
}

#[test]
fn file_hash_is_plain_blake3_over_the_whole_or_the_pieces() {
    for body in [&b""[..], &b"x"[..], &[0xff_u8; 1000][..]] {
        assert_eq!(file_hash(body), *blake3::hash(body).as_bytes());
        let mut streamed = FileHasher::new();
        for chunk in body.chunks(7) {
            streamed.update(chunk);
        }
        assert_eq!(streamed.finish(), file_hash(body));
        let mut written = FileHasher::default();
        written.write_all(body).expect("a hasher write cannot fail");
        written.flush().expect("a hasher flush cannot fail");
        assert_eq!(written.finish(), file_hash(body));
        assert_ne!(&file_hash(body), Id::of(ALPHA, &[body]).as_bytes());
    }
}

// (b) The canonical record form.

#[derive(serde::Serialize)]
struct TwoFields {
    b: u8,
    a: bool,
}

#[test]
fn a_struct_is_a_map_sorted_by_encoded_key() {
    // {"a": true, "b": 1}: fixmap 2, "a", true, "b", 1, whatever the field order.
    let bytes = canonical_bytes(&TwoFields { b: 1, a: true }).expect("encodes");
    assert_eq!(bytes, [0x82, 0xa1, b'a', 0xc3, 0xa1, b'b', 0x01]);
}

/// A map whose `Serialize` writes the given entries in the order given.
struct EntriesInOrder<V>(Vec<(&'static str, V)>);

impl<V: serde::Serialize> serde::Serialize for EntriesInOrder<V> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

/// One value of the map in the test below: a number, a text, or the inner map.
#[derive(serde::Serialize)]
#[serde(untagged)]
enum Entry {
    Number(u8),
    Text(&'static str),
    Inner(EntriesInOrder<Option<[u8; 2]>>),
}

#[test]
fn one_map_in_two_key_orders_has_one_form() {
    // {"b": 1, "a": {"y": [1, 2], "x": null}, "ab": "s"}, written in two orders.
    let forward = EntriesInOrder(vec![
        ("b", Entry::Number(1)),
        ("a", Entry::Inner(EntriesInOrder(vec![("y", Some([1, 2])), ("x", None)]))),
        ("ab", Entry::Text("s")),
    ]);
    let backward = EntriesInOrder(vec![
        ("ab", Entry::Text("s")),
        ("a", Entry::Inner(EntriesInOrder(vec![("x", None), ("y", Some([1, 2]))]))),
        ("b", Entry::Number(1)),
    ]);
    // The two differ as written: the plain named encoding keeps each one's own order.
    assert_ne!(
        rmp_serde::to_vec_named(&forward).expect("encodes"),
        rmp_serde::to_vec_named(&backward).expect("encodes")
    );
    let forward_bytes = canonical_bytes(&forward).expect("encodes");
    assert_eq!(forward_bytes, canonical_bytes(&backward).expect("encodes"));
    let sorted: BTreeMap<&str, u8> = [("b", 1), ("a", 2)].into_iter().collect();
    let unsorted = EntriesInOrder(vec![("b", 1_u8), ("a", 2_u8)]);
    assert_eq!(canonical_bytes(&sorted).expect("encodes"), canonical_bytes(&unsorted).expect("encodes"));
    // Keys sort by their encoded bytes: "a" (a1 61), then "b" (a1 62), then "ab"
    // (a2 61 62), because the length header is the first byte compared.
    let mut expected = vec![0x83, 0xa1, b'a', 0x82, 0xa1, b'x', 0xc0, 0xa1, b'y', 0x92, 1, 2];
    expected.extend_from_slice(&[0xa1, b'b', 1, 0xa2, b'a', b'b', 0xa1, b's']);
    assert_eq!(forward_bytes, expected);
}

#[test]
fn every_nan_has_one_spelling_and_negative_zero_stays() {
    let canonical_nan = [0xcb, 0x7f, 0xf8, 0, 0, 0, 0, 0, 0];
    for nan in [f64::NAN, -f64::NAN, f64::from_bits(0x7ff8_0000_0000_0001), f64::from_bits(0xfff0_0000_0000_0001)] {
        assert_eq!(canonical_bytes(&nan).expect("encodes"), canonical_nan);
    }
    assert_eq!(canonical_bytes(&f32::NAN).expect("encodes"), canonical_nan);
    assert_eq!(canonical_bytes(&-0.0_f64).expect("encodes"), [0xcb, 0x80, 0, 0, 0, 0, 0, 0, 0]);
    assert_ne!(canonical_bytes(&-0.0_f64).expect("encodes"), canonical_bytes(&0.0_f64).expect("encodes"));
    assert_eq!(canonical_bytes(&f64::INFINITY).expect("encodes"), [0xcb, 0x7f, 0xf0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        canonical_bytes(&f32::NEG_INFINITY).expect("encodes"),
        canonical_bytes(&f64::NEG_INFINITY).expect("encodes")
    );
    assert_eq!(canonical_bytes(&1.5_f32).expect("encodes"), canonical_bytes(&1.5_f64).expect("encodes"));
    // NaN is not null: the JSON forms alias them, this form does not.
    assert_ne!(canonical_bytes(&Some(f64::NAN)).expect("encodes"), canonical_bytes(&None::<f64>).expect("encodes"));
}

#[test]
fn integers_take_the_shortest_form_and_u64_max_is_exact() {
    assert_eq!(
        canonical_bytes(&u64::MAX).expect("encodes"),
        [0xcf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
    );
    assert_eq!(canonical_bytes(&i64::MIN).expect("encodes"), [0xd3, 0x80, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(canonical_bytes(&5_i64).expect("encodes"), [0x05]);
    assert_eq!(canonical_bytes(&5_u64).expect("encodes"), [0x05]);
    assert_eq!(canonical_bytes(&200_i32).expect("encodes"), [0xcc, 200]);
    assert_eq!(canonical_bytes(&-1_i64).expect("encodes"), [0xff]);
    assert_eq!(canonical_bytes(&-200_i64).expect("encodes"), [0xd1, 0xff, 0x38]);
    assert_eq!(
        canonical_bytes(&(i64::MAX as u64)).expect("encodes"),
        canonical_bytes(&i64::MAX).expect("encodes")
    );
}

/// A map whose `Serialize` writes the given keys in order, each with the value 0.
struct KeysInOrder<K>(Vec<K>);

impl<K: serde::Serialize> serde::Serialize for KeysInOrder<K> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for key in &self.0 {
            map.serialize_entry(key, &0_u8)?;
        }
        map.end()
    }
}

/// Two map keys that differ only before canonicalization: 1.0 as f32 and as f64.
struct FloatKeys;

impl serde::Serialize for FloatKeys {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry(&1.0_f32, &0_u8)?;
        map.serialize_entry(&1.0_f64, &1_u8)?;
        map.end()
    }
}

#[test]
fn a_duplicate_key_is_refused() {
    let duplicate = KeysInOrder(vec!["a", "b", "a"]);
    assert_eq!(canonical_bytes(&duplicate), Err(CanonicalBytesError::DuplicateKey));
    assert_eq!(canonical_bytes(&FloatKeys), Err(CanonicalBytesError::DuplicateKey));
    let nested = BTreeMap::from([("outer", KeysInOrder(vec!["k", "k"]))]);
    assert_eq!(canonical_bytes(&nested), Err(CanonicalBytesError::DuplicateKey));
    assert_eq!(
        canonical_bytes(&KeysInOrder(vec!["b", "a"])).expect("encodes"),
        canonical_bytes(&KeysInOrder(vec!["a", "b"])).expect("encodes")
    );
}

/// A byte string serialized as bytes, not as a sequence of numbers.
struct Bytes(&'static [u8]);

impl serde::Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}

#[test]
fn bytes_strings_and_arrays_keep_their_kinds() {
    assert_eq!(canonical_bytes(&Bytes(b"ab")).expect("encodes"), [0xc4, 2, b'a', b'b']);
    assert_eq!(canonical_bytes(&"ab").expect("encodes"), [0xa2, b'a', b'b']);
    assert_eq!(canonical_bytes(&vec![b'a', b'b']).expect("encodes"), [0x92, b'a', b'b']);
    assert_eq!(canonical_bytes(&Vec::<u8>::new()).expect("encodes"), [0x90]);
    assert_eq!(canonical_bytes(&"").expect("encodes"), [0xa0]);
    assert_eq!(canonical_bytes(&()).expect("encodes"), [0xc0]);
    assert_eq!(canonical_bytes(&None::<u8>).expect("encodes"), [0xc0]);
}

/// A MessagePack value read from its bytes, as a site that holds an `rmpv::Value` has it.
fn read_value(bytes: &[u8]) -> rmpv::Value {
    rmpv::decode::read_value(&mut &bytes[..]).expect("decodes")
}

#[test]
fn a_value_keeps_an_invalid_utf8_string_apart_from_a_binary() {
    // `a1 ff` is a one-byte string that is not valid UTF-8; `c4 01 ff` is a binary.
    let invalid_string = read_value(&[0xa1, 0xff]);
    let binary = read_value(&[0xc4, 0x01, 0xff]);
    assert_eq!(canonical_value_bytes(&invalid_string).expect("encodes"), [0xa1, 0xff]);
    assert_eq!(canonical_value_bytes(&binary).expect("encodes"), [0xc4, 0x01, 0xff]);
    // {"b": 1, "a": 2 as a u16}: the map sorts and the integer takes its shortest
    // form, as the serde door writes the same map.
    let map = read_value(&[0x82, 0xa1, b'b', 0x01, 0xa1, b'a', 0xcd, 0x00, 0x02]);
    let expected = [0x82, 0xa1, b'a', 0x02, 0xa1, b'b', 0x01];
    assert_eq!(canonical_value_bytes(&map).expect("encodes"), expected);
    let same_map: BTreeMap<&str, u16> = [("b", 1), ("a", 2)].into_iter().collect();
    assert_eq!(canonical_bytes(&same_map).expect("encodes"), expected);
    let duplicate = read_value(&[0x82, 0xa1, b'x', 0x01, 0xa1, b'x', 0x02]);
    assert_eq!(canonical_value_bytes(&duplicate), Err(CanonicalBytesError::DuplicateKey));
}

#[test]
fn a_value_nested_in_many_maps_keeps_its_bytes() {
    // 256 one-entry maps around one string: the 256 map headers and keys, then the string.
    let mut value = rmpv::Value::from("leaf");
    for _ in 0..256 {
        value = rmpv::Value::Map(vec![(rmpv::Value::from("k"), value)]);
    }
    let mut expected = Vec::new();
    for _ in 0..256 {
        expected.extend_from_slice(&[0x81, 0xa1, b'k']);
    }
    expected.extend_from_slice(&[0xa4, b'l', b'e', b'a', b'f']);
    assert_eq!(canonical_value_bytes(&value).expect("encodes"), expected);
}

#[derive(serde::Serialize)]
enum Shape {
    Unit,
    Newtype(u8),
}

#[test]
fn a_unit_variant_is_its_name_and_others_are_one_entry_maps() {
    assert_eq!(canonical_bytes(&Shape::Unit).expect("encodes"), [0xa4, b'U', b'n', b'i', b't']);
    let mut newtype = vec![0x81, 0xa7];
    newtype.extend_from_slice(b"Newtype");
    newtype.push(0x07);
    assert_eq!(canonical_bytes(&Shape::Newtype(7)).expect("encodes"), newtype);
}

#[test]
fn of_record_is_of_over_the_canonical_bytes() {
    let record = TwoFields { b: 9, a: false };
    let bytes = canonical_bytes(&record).expect("encodes");
    let by_record = Id::of_record(ALPHA, &record).expect("encodes");
    assert_eq!(by_record, Id::of(ALPHA, &[&bytes]));
    let mut fingerprinter = Fingerprinter::new(ALPHA);
    fingerprinter.record(&record).expect("encodes");
    assert_eq!(fingerprinter.finish(), by_record);
    assert_eq!(Id::of_record(ALPHA, &KeysInOrder(vec!["x", "x"])), Err(CanonicalBytesError::DuplicateKey));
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

#[derive(serde::Serialize)]
struct DeclaredV2Written {
    name: String,
    size: u32,
    /// The new field without `skip_serializing_if`: an unset one is written, as nil under its name.
    note: Option<String>,
}

/// The other half of the rule: a new field that is written when it is unset changes the bytes of
/// every old value. So a pin is taken over the bytes as stored, and a new field is left out of
/// the bytes while it is unset.
#[test]
fn a_new_field_that_is_written_when_unset_changes_the_old_bytes() {
    let old = DeclaredV1 { name: "inbox".to_owned(), size: 3 };
    let written = DeclaredV2Written { name: "inbox".to_owned(), size: 3, note: None };
    let old_bytes = canonical_bytes(&old).expect("encodes");
    let written_bytes = canonical_bytes(&written).expect("encodes");
    assert_ne!(old_bytes, written_bytes);
    assert_eq!(written_bytes.len(), old_bytes.len() + b"\xa4note\xc0".len());
    assert_ne!(Id::of(ALPHA, &[&old_bytes]), Id::of_record(ALPHA, &written).expect("encodes"));
    // The stored bytes still read as the new type, and their pin is the pin of those bytes.
    assert_eq!(rmp_serde::from_slice::<DeclaredV2>(&written_bytes).expect("reads").note, None);
}

// The id's stored form: one binary of 33 bytes; its hex text where people read.

core_base::typed_id!(
    /// A typed id for the rules of the stored form.
    ThingId, "testing.thing.v1"
);

/// A value written in a form people read: MessagePack that says so, the one such form this crate can name.
fn bytes_for_people<T: serde::Serialize>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.serialize(&mut rmp_serde::Serializer::new(&mut out).with_human_readable()).expect("encodes");
    out
}

/// An id read from MessagePack bytes, by a reader of a binary form or of a form people read.
fn read_id(bytes: &[u8], for_people: bool) -> Option<Id> {
    use serde::Deserialize as _;
    if for_people {
        Id::deserialize(&mut rmp_serde::Deserializer::new(bytes).with_human_readable()).ok()
    } else {
        rmp_serde::from_slice(bytes).ok()
    }
}

#[test]
fn an_id_is_one_binary_of_33_bytes_and_its_hex_text_where_people_read() {
    let id = Id::of(ALPHA, &[b"stored"]);
    let typed = ThingId(id);
    let binary = [&[0xc4, 33][..], &id.to_stored()].concat();
    assert_eq!(canonical_bytes(&id).expect("encodes"), binary);
    assert_eq!(canonical_bytes(&typed).expect("encodes"), binary, "a typed id is stored as its id");
    assert_eq!(rmp_serde::to_vec(&typed).expect("encodes"), binary, "by position or by name, the same binary");
    assert_eq!(read_canonical::<Id>(&binary), Ok(id));
    assert_eq!(read_canonical::<ThingId>(&binary), Ok(typed));
    let text = [&[0xd9, 66][..], id.to_hex().as_bytes()].concat();
    assert_eq!(bytes_for_people(&id), text);
    assert_eq!(bytes_for_people(&typed), text);
    assert_eq!(id.to_hex(), id.to_hex().to_lowercase());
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

#[test]
fn the_strict_reader_takes_only_the_canonical_bytes() {
    let record = DeclaredV2 { name: "tea".to_owned(), size: 3, note: None };
    let bytes = canonical_bytes(&record).expect("encodes");
    assert_eq!(bytes, [&[0x82, 0xa4][..], b"name", &[0xa3], b"tea", &[0xa4], b"size", &[0x03]].concat());
    assert_eq!(read_canonical::<DeclaredV2>(&bytes), Ok(record));
    let refused = |bytes: &[u8]| read_canonical::<DeclaredV2>(bytes).expect_err("not the canonical bytes");
    // A trailing byte.
    assert_eq!(refused(&[&bytes[..], &[0xc0]].concat()), CanonicalReadError::NotCanonical);
    // The keys in the other order.
    let other_order = [&[0x82, 0xa4][..], b"size", &[0x03, 0xa4], b"name", &[0xa3], b"tea"].concat();
    assert_eq!(refused(&other_order), CanonicalReadError::NotCanonical);
    // A key twice, in a record and in a map.
    let twice = [&[0x83, 0xa4][..], b"name", &[0xa3], b"tea", &[0xa4], b"size", &[0x03, 0xa4], b"size", &[0x03]].concat();
    assert!(matches!(refused(&twice), CanonicalReadError::Unreadable(_)));
    let map_twice = [0x82, 0x01, 0x05, 0x01, 0x05];
    assert_eq!(read_canonical::<BTreeMap<u8, u8>>(&map_twice), Err(CanonicalReadError::NotCanonical));
    assert_eq!(read_canonical::<BTreeMap<u8, u8>>(&[0x81, 0x01, 0x05]), Ok(BTreeMap::from([(1, 5)])));
    // A longer spelling of the same number, and of the same length.
    let wide_number = [&[0x82, 0xa4][..], b"name", &[0xa3], b"tea", &[0xa4], b"size", &[0xcd, 0x00, 0x03]].concat();
    assert_eq!(refused(&wide_number), CanonicalReadError::NotCanonical);
    let wide_length = [&[0x82, 0xa4][..], b"name", &[0xd9, 0x03], b"tea", &[0xa4], b"size", &[0x03]].concat();
    assert_eq!(refused(&wide_length), CanonicalReadError::NotCanonical);
    // An unset field spelled out, and a field the type does not know: each would be a second run of bytes for one value.
    let unset_spelled = [&[0x83, 0xa4][..], b"name", &[0xa3], b"tea", &[0xa4], b"note", &[0xc0, 0xa4], b"size", &[0x03]].concat();
    assert_eq!(refused(&unset_spelled), CanonicalReadError::NotCanonical);
    let unknown_field = [&[0x83, 0xa4][..], b"name", &[0xa3], b"tea", &[0xa4], b"size", &[0x03, 0xa4], b"zeta", &[0xc0]].concat();
    assert_eq!(refused(&unknown_field), CanonicalReadError::NotCanonical);
    // By position instead of by name, and bytes that are no value at all.
    assert_eq!(refused(&rmp_serde::to_vec(&DeclaredV1 { name: "tea".to_owned(), size: 3 }).expect("encodes")), CanonicalReadError::NotCanonical);
    assert!(matches!(refused(&[0x01]), CanonicalReadError::Unreadable(_)));
    assert!(matches!(refused(&[]), CanonicalReadError::Unreadable(_)));
}
