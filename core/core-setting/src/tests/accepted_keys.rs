//! The keys whose default the vault accepted, on two machines that open under different builds apart (the read of
//! the whole core before the fan-out, finding H10).

use super::*;
use core_rows::store::{Row, RowKey};

/// The table of keys of a build that declares `more` beside the test keys.
fn build_with(more: &[(&'static str, i64)]) -> KeyTable {
    build_adding(more.iter().map(|(name, default)| KeyDecl::new(Name::new(name), Value::Int(*default), Value::Int(0), CompareRule::SmallerIsStricter)).collect())
}

/// The commit of an open under `keys`, at `when`: the defaults of the keys new in that build.
fn open_under(store: &Store, w: &mut WriteHandle, keys: &KeyTable, when: u64) {
    let batch = keys_new_in_build(&store.snapshot(), keys).expect("the list of accepted keys stands");
    w.apply(Change::from_batch(batch, &Stamp { when: Moment(when), ..stamp("an open") })).expect("the open's commit lands");
}

/// Lands on a machine the rows of Setting's two tables that travel, each where it is the later one: what Replica's
/// merge of a row of a table does when two machines meet.
fn land(store: &Store, w: &mut WriteHandle, rows: Vec<(Name, Vec<u8>, Row)>) {
    for (table, key, row) in rows {
        let key = RowKey::new(table, key);
        if store.snapshot().get(&key).is_none_or(|held| row.stamp.when > held.stamp.when) {
            w.apply(Change::from_batch(Batch::new().put(Draft::new(key, row.kind, row.place, row.body)), &row.stamp)).expect("the row lands");
        }
    }
}

fn rows_that_travel(store: &Store) -> Vec<(Name, Vec<u8>, Row)> {
    let rows_of = |table: Name| store.snapshot().scan(&table, b"").into_iter().map(move |(key, row)| (table.clone(), key, row));
    rows_of(TABLE_ACCEPTED).chain(rows_of(TABLE_DEFAULT)).collect()
}

/// The door: `Gate::open` writes the defaults of the keys new in its build, and ends on the refusal of that commit.
/// Setting's half only: the meeting is `land` above, a model by hand of Replica's merge of a row of a table (the
/// later stamp wins, row by row); the test with a real receive is the Gate's.
/// The promise (SG-1): two machines that hold the same rows reach one state. Here each accepts a key the other's
/// build does not know; after they meet both hold both keys, and the next open of each finds nothing new.
#[test]
fn two_machines_that_accept_different_keys_apart_both_hold_every_key_after_they_meet() {
    let (first, second) = (("test.added_first", 4), ("test.added_second", 6));
    let (build_two, build_three) = (build_with(&[first]), build_with(&[first, second]));
    let ((store_a, mut a, _), (store_b, mut b, _)) = (opened(), opened());
    open_under(&store_a, &mut a, &build_three, 2);
    open_under(&store_b, &mut b, &build_two, 3);
    let (from_a, from_b) = (rows_that_travel(&store_a), rows_that_travel(&store_b));
    land(&store_a, &mut a, from_b);
    land(&store_b, &mut b, from_a);
    open_under(&store_a, &mut a, &build_three, 4);
    open_under(&store_b, &mut b, &build_two, 4);
    // The second machine is updated: the key it learns is accepted already, with the default the first one wrote.
    open_under(&store_b, &mut b, &build_three, 5);
    for store in [&store_a, &store_b] {
        assert!(keys_new_in_build(&store.snapshot(), &build_three).unwrap().is_empty(), "nothing is new on either machine");
        assert_eq!(read(store, &build_three, &Name::new(first.0), &ReadAt::vault()).value, Value::Int(4));
        assert_eq!(read(store, &build_three, &Name::new(second.0), &ReadAt::vault()).value, Value::Int(6));
    }
}

/// The door: the same commit of `Gate::open`, on a vault whose first row of accepted keys was replaced by a shorter
/// one (a list written before each key had a row of its own, merged whole by the later stamp; or one row from a
/// machine that is in). The promise: a default row that stands is taken as it is, the open lands, and the key is
/// accepted again, so its default, lost later, is still not written again from the build (SG-2).
#[test]
fn a_key_whose_default_row_stands_and_whose_name_left_the_list_does_not_stop_the_open() {
    let (store, mut w, keys) = opened();
    apply(&mut w, accept_default(&store.snapshot(), &keys, &CAP, Value::Int(7)).unwrap(), "the Owner accepts another default");
    let shorter = AcceptedKeys { keys: keys.iter().map(|d| d.name.clone()).filter(|k| *k != CAP).collect() };
    apply(&mut w, Batch::new().put(Draft::of(accepted_row_key(), KIND_ACCEPTED, store_place(&SettingPlace::Vault), &shorter)), "the shorter list");
    open_under(&store, &mut w, &keys, 2);
    assert_eq!(read_default(&store.snapshot(), keys.get(&CAP).unwrap()), DefaultRead::Accepted(Value::Int(7)), "the default that stood, not the build's");
    assert!(keys_new_in_build(&store.snapshot(), &keys).unwrap().is_empty(), "the key is accepted again");
    apply(&mut w, Batch::new().delete(default_row_key(&CAP)), "loss");
    assert!(keys_new_in_build(&store.snapshot(), &keys).unwrap().is_empty(), "accepted, then lost: not written again");
    // An empty list (one row from a machine that is in) stops no open either: every default that stands is taken.
    apply(&mut w, Batch::new().put(Draft::of(accepted_row_key(), KIND_ACCEPTED, store_place(&SettingPlace::Vault), &AcceptedKeys { keys: BTreeSet::new() })), "an empty list");
    open_under(&store, &mut w, &keys, 3);
    assert_eq!(read(&store, &keys, &WAIT, &ReadAt::vault()).value, Value::Int(60));
}
