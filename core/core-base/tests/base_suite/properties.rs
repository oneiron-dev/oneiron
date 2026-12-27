//! The old engine's fixes that land on Fingerprint and Register, held as properties (the ids are
//! those of `PROPERTIES-ALL.tsv`; harness H7, "one form", unless a test says otherwise).
//!
//! A property whose code did not come over (a counter search, a reserved range of derived ids, a
//! session key, a table of kind bytes) is one line in `NOTES.md`, not a test.

use core_base::fingerprint::{
    CanonicalBytesError, canonical_value_bytes,
};
use core_base::register::{Life, Row, WORD_NO_SUCH_MOVE, Words};
use proptest::prelude::*;

// ---------------------------------------------------------------------------------------------
// What the properties draw from
// ---------------------------------------------------------------------------------------------

fn as_slices(parts: &[Vec<u8>]) -> Vec<&[u8]> {
    parts.iter().map(Vec::as_slice).collect()
}

/// Any MessagePack value with distinct text keys in each map; the maps' entries in a drawn order.
fn any_value() -> impl Strategy<Value = rmpv::Value> {
    let leaf = prop_oneof![
        Just(rmpv::Value::Nil),
        any::<bool>().prop_map(rmpv::Value::from),
        any::<i64>().prop_map(rmpv::Value::from),
        any::<u64>().prop_map(rmpv::Value::from),
        any::<f64>().prop_map(rmpv::Value::from),
        any::<f32>().prop_map(rmpv::Value::from),
        "[a-z]{0,6}".prop_map(rmpv::Value::from),
        prop::collection::vec(any::<u8>(), 0..6).prop_map(rmpv::Value::Binary),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(rmpv::Value::Array),
            prop::collection::btree_map("[a-z]{0,4}", inner, 0..4)
                .prop_map(|entries| entries.into_iter().collect::<Vec<_>>())
                .prop_shuffle()
                .prop_map(|entries| {
                    rmpv::Value::Map(entries.into_iter().map(|(key, value)| (rmpv::Value::from(key), value)).collect())
                }),
        ]
    })
}

core_base::typed_id!(
    /// A typed id held in a record of the strict reader's properties.
    HeldId, "testing.held"
);

/// The same value with the entries of every map turned round.
fn maps_reversed(value: &rmpv::Value) -> rmpv::Value {
    match value {
        rmpv::Value::Array(items) => rmpv::Value::Array(items.iter().map(maps_reversed).collect()),
        rmpv::Value::Map(entries) => {
            rmpv::Value::Map(entries.iter().rev().map(|(key, value)| (key.clone(), maps_reversed(value))).collect())
        }
        other => other.clone(),
    }
}

// ---------------------------------------------------------------------------------------------
// Fingerprint
// ---------------------------------------------------------------------------------------------

proptest! {
    /// H7 on the canonical record form: a value has one form whatever the order of its maps'
    /// entries (exact), the form reads back as the value and writes itself again (sound: the bytes
    /// lose nothing), and two entries with one key have no form at all.
    #[test]
    fn a_value_has_one_canonical_form_that_reads_back(value in any_value()) {
        let bytes = canonical_value_bytes(&value).unwrap();
        prop_assert_eq!(&canonical_value_bytes(&maps_reversed(&value)).unwrap(), &bytes);
        let read = rmpv::decode::read_value(&mut bytes.as_slice()).unwrap();
        prop_assert_eq!(&canonical_value_bytes(&read).unwrap(), &bytes, "the form is its own canonical form");
        let twice = rmpv::Value::Map(vec![(rmpv::Value::from("k"), value.clone()), (rmpv::Value::from("k"), value)]);
        prop_assert_eq!(canonical_value_bytes(&twice), Err(CanonicalBytesError::DuplicateKey));
    }
}

proptest! {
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

// ---------------------------------------------------------------------------------------------
// Register
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Draft,
    Open,
    Closed,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Move {
    Open,
    Close,
    Amend,
}
const STATES: [State; 3] = [State::Draft, State::Open, State::Closed];
const MOVES: [Move; 3] = [Move::Open, Move::Close, Move::Amend];

fn any_state() -> impl Strategy<Value = State> {
    prop::sample::select(STATES.to_vec())
}
fn any_move() -> impl Strategy<Value = Move> {
    prop::sample::select(MOVES.to_vec())
}

/// A closed list of words, as a notion declares its refusal words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Words)]
#[serde(rename_all = "snake_case")]
#[register("test.refusal")]
enum RefusalWord {
    NoSuchMove,
    MissingPower,
    Stale,
}

proptest! {
    /// RG1: a move is made only when it is a row of the table, and a refusal names its own cause:
    /// the word of a move that is no row, and in its sentence this table, this state, this move.
    #[test]
    fn rg1_a_life_makes_only_its_rows_and_a_refusal_names_its_own_move(
        rows in prop::collection::btree_set((0_usize..3, 0_usize..3, 0_usize..3), 0..10),
        from in any_state(), by in any_move(), to in any_state(),
    ) {
        let rows: Vec<Row<State, Move>> =
            rows.iter().map(|&(from, by, to)| Row { from: STATES[from], by: MOVES[by], to: STATES[to], keeps: &[] }).collect();
        let life = Life { of: "test, the drawn table", rows: rows.leak() };
        prop_assert!(life.faults(&[]).is_empty());
        let ends: Vec<State> = life.rows.iter().filter(|row| row.from == from && row.by == by).map(|row| row.to).collect();
        prop_assert_eq!(life.ends(from, by), ends.clone());
        prop_assert_eq!(life.allows(from, by), !ends.is_empty());
        prop_assert_eq!(life.is_end(from), !life.rows.iter().any(|row| row.from == from));
        match life.go(from, by, to) {
            Ok(end) => {
                prop_assert!(ends.contains(&to));
                prop_assert_eq!(end, to);
            }
            Err(refusal) => {
                prop_assert!(!ends.contains(&to));
                prop_assert_eq!(&refusal.word, &WORD_NO_SUCH_MOVE);
                for names in [life.of.to_string(), format!("{by:?}"), format!("from {from:?}"), format!("to {to:?}")] {
                    prop_assert!(refusal.why.contains(&names), "{} must name {}", refusal.why, names);
                }
            }
        }
        match life.only(from, by) {
            Ok(end) => prop_assert_eq!(vec![end], ends),
            Err(refusal) => {
                prop_assert_ne!(ends.len(), 1);
                prop_assert_eq!(&refusal.word, &WORD_NO_SUCH_MOVE);
            }
        }
    }
}
