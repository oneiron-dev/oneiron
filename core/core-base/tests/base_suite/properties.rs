use core_base::fingerprint::{CanonicalBytesError, canonical_value_bytes};
use core_base::register::{Life, Row, WORD_NO_SUCH_MOVE};
use proptest::prelude::*;
use rmpv::Value;

fn as_slices(parts: &[Vec<u8>]) -> Vec<&[u8]> {
    parts.iter().map(Vec::as_slice).collect()
}

/// Any MessagePack value with distinct text keys in each map; the maps' entries in a drawn order.
fn any_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Nil),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        any::<f32>().prop_map(Value::from),
        "[a-z]{0,6}".prop_map(Value::from),
        prop::collection::vec(any::<u8>(), 0..6).prop_map(Value::Binary),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::btree_map("[a-z]{0,4}", inner, 0..4)
                .prop_map(|entries| entries.into_iter().collect::<Vec<_>>())
                .prop_shuffle()
                .prop_map(|entries| {
                    Value::Map(entries.into_iter().map(|(key, value)| (Value::from(key), value)).collect())
                }),
        ]
    })
}

core_base::typed_id!(HeldId, "testing.held");

/// The same value with the entries of every map turned round.
fn maps_reversed(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(maps_reversed).collect()),
        Value::Map(entries) => {
            Value::Map(entries.iter().rev().map(|(key, value)| (key.clone(), maps_reversed(value))).collect())
        }
        other => other.clone(),
    }
}

proptest! {
    #[test]
    fn a_value_has_one_canonical_form_that_reads_back(value in any_value()) {
        let bytes = canonical_value_bytes(&value).unwrap();
        prop_assert_eq!(&canonical_value_bytes(&maps_reversed(&value)).unwrap(), &bytes);
        let read = rmpv::decode::read_value(&mut bytes.as_slice()).unwrap();
        prop_assert_eq!(&canonical_value_bytes(&read).unwrap(), &bytes, "the form is its own canonical form");
        let twice = Value::Map(vec![(Value::from("k"), value.clone()), (Value::from("k"), value)]);
        prop_assert_eq!(canonical_value_bytes(&twice), Err(CanonicalBytesError::DuplicateKey));
    }

    #[test]
    fn stored_and_hex_ids_keep_order_and_hash_lookups(
        left in any::<[u8; 32]>(), right in any::<[u8; 32]>(),
    ) {
        use core_base::{Id, hex};
        use std::collections::HashMap;

        let a = HeldId::of(&[&left]).id();
        let b = HeldId::of(&[&right]).id();
        prop_assert_eq!(a.cmp(&b), a.to_stored().cmp(&b.to_stored()));
        prop_assert_eq!(a.cmp(&b), a.to_hex().cmp(&b.to_hex()));
        let index = HashMap::from([(a, left)]);
        let stored = hex::decode::<33>(&a.to_hex()).unwrap();
        prop_assert_eq!(stored, a.to_stored());
        let read = Id::from_stored(&stored).unwrap();
        prop_assert_eq!(read, a);
        prop_assert_eq!(index.get(&read), Some(&left));
        prop_assert!(Id::from_stored(&stored[..32]).is_none());
    }

    #[test]
    fn a_typed_record_has_one_encoding_and_consumes_the_whole_input(
        parts in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..5),
        fields in prop::collection::btree_map("[a-z]{1,6}", any::<i64>(), 0..6),
    ) {
        use core_base::fingerprint::{CanonicalReadError, canonical_bytes, read_canonical};
        type Record = (HeldId, std::collections::BTreeMap<String, i64>);

        let record = (HeldId::of(&as_slices(&parts)), fields);
        let mut bytes = canonical_bytes(&record).unwrap();
        let read = read_canonical::<Record>(&bytes).unwrap();
        prop_assert_eq!(&read, &record);
        prop_assert_eq!(&canonical_bytes(&read).unwrap(), &bytes);
        prop_assert!(read_canonical::<Record>(&bytes[..bytes.len() - 1]).is_err());
        bytes.push(0);
        prop_assert_eq!(read_canonical::<Record>(&bytes), Err(CanonicalReadError::NotCanonical));
    }
}

#[test]
fn rg1_a_life_makes_only_its_rows_and_a_refusal_names_its_own_move() {
    const fn row(from: u8, by: u8, to: u8) -> Row<u8, u8> {
        Row { from, by, to, keeps: &[] }
    }
    // Every transition occurs once. Separate alternatives and keep them out of numeric order.
    const ROWS: [Row<u8, u8>; 27] = {
        let mut rows = [row(0, 0, 0); 27];
        let mut i = 0u8;
        while i < 27 {
            rows[i as usize] = row(i % 3, i / 3 % 3, [2, 0, 1][(i / 9) as usize]);
            i += 1;
        }
        rows
    };
    for start in 0..=ROWS.len() {
        for end in start..=ROWS.len() {
            let rows = &ROWS[start..end];
            let life = Life { of: "table", rows };
            assert!(life.faults(&[]).is_empty());
            for from in 0..3 {
                assert_eq!(life.is_end(from), rows.iter().all(|r| r.from != from));
                for by in 0..3 {
                    let ends: Vec<_> = rows.iter().filter(|r| (r.from, r.by) == (from, by)).map(|r| r.to).collect();
                    assert_eq!(life.ends(from, by), ends);
                    assert_eq!(life.allows(from, by), !ends.is_empty());
                    match ends.as_slice() {
                        [only] => assert_eq!(life.only(from, by).unwrap(), *only),
                        _ => assert_eq!(life.only(from, by).unwrap_err().word, WORD_NO_SUCH_MOVE),
                    }
                    for to in 0..3 {
                        let result = life.go(from, by, to);
                        if rows.contains(&row(from, by, to)) {
                            assert_eq!(result.unwrap(), to);
                        } else {
                            let refused = result.unwrap_err();
                            assert_eq!(refused.word, WORD_NO_SUCH_MOVE);
                            assert_eq!(refused.why, format!("table: no move {by} from {from} to {to}"));
                        }
                    }
                }
            }
        }
    }
}
