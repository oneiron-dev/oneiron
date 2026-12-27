//! The rule by identity is a join over three rows (RP-10, RP-2): of the contents that arrive
//! under one identity the one with the smallest id stands on every machine and every other is set
//! aside for a person, whatever the order of arrival. The id that orders two contents leaves the
//! stamp out (`copies::travelling_version`), so one content has one place in the order however
//! often it is put again. Two rings are held here: three contents (the ring that a rule "of one
//! machine the later writing stands" turns into three ends), and one content under two stamps
//! with another content whose row version lies between the two.

use crate::copies::travelling_version;
use crate::merge::MergeRule;
use crate::tests::{Copy, RECEIPT, Vault, mid, permutations, row_by, set_aside_rows, world};
use crate::unit::{CarriedRow, Unit};
use core_rows::store::{Row, RowKey, View};

/// Machine a's first writing, its second, and machine b's, with their contents in the ring's
/// order: a's first below b's below a's second. Drawn until that order is met.
fn ring() -> [Row; 3] {
    let draw = |n: u32| {
        let a1 = row_by("a", 1, RECEIPT, world("w1"), &format!("the first reading of a, draw {n}"));
        let a2 = row_by("a", 2, RECEIPT, world("w1"), &format!("the second reading of a, draw {n}"));
        let b1 = row_by("b", 1, RECEIPT, world("w1"), &format!("the reading of b, draw {n}"));
        (travelling_version(&a1) < travelling_version(&b1) && travelling_version(&b1) < travelling_version(&a2)).then_some([a1, a2, b1])
    };
    (0..).find_map(draw).expect("one of six orders of three hashes is met within a few draws")
}

/// ONE content of machine a under two stamps (put, and put again) and one content of machine b,
/// their row versions (stamp included) in the ring's order: a's first row below b's below a's
/// second. `a_stands` says which content has the smaller id without the stamp. Drawn until met.
fn ring_of_one_content_twice(a_stands: bool) -> [Row; 3] {
    let draw = |n: u32| {
        let reading = format!("the reading of a, draw {n}");
        let first = row_by("a", 10, RECEIPT, world("w1"), &reading);
        let again = row_by("a", 20, RECEIPT, world("w1"), &reading);
        let b1 = row_by("b", 15, RECEIPT, world("w1"), &format!("the reading of b, draw {n}"));
        let in_ring = first.version() < b1.version() && b1.version() < again.version();
        (in_ring && (travelling_version(&first) < travelling_version(&b1)) == a_stands).then_some([first, again, b1])
    };
    (0..).find_map(draw).expect("one of twelve cases of four hashes is met within some draws")
}

/// What one machine holds after `rows` (the first two written by machine a, the third by machine
/// b) arrived in `order`: the standing row and the rows set aside, by version.
fn end(machine: &str, rows: &[Row; 3], order: &[usize]) -> (Option<Row>, Vec<Row>) {
    let v = Vault::of(&["a", "b", "x", "y"]);
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    let mut c = Copy::new(machine, true, false);
    for &i in order {
        let unit = Unit::Row(CarriedRow::new(key.clone(), rows[i].clone(), MergeRule::ByIdentity, Vec::new()));
        c.take(&v, mid(["a", "a", "b"][i]), &unit).expect("a row of the ring is taken or set aside, never refused");
    }
    let mut aside: Vec<Row> = set_aside_rows(&c.view()).into_iter().filter(|(_, b)| b.key == key).map(|(_, b)| b.row).collect();
    aside.sort_by_key(|r| r.version());
    (c.view().get(&key), aside)
}

#[test]
fn three_contents_under_one_identity_end_alike_on_two_machines_in_every_order_of_arrival() {
    let rows = ring();
    let [a1, a2, b1] = &rows;
    let mut others = vec![b1.clone(), a2.clone()];
    others.sort_by_key(|r| r.version());
    let expected = (Some(a1.clone()), others);
    for on_x in permutations(3) {
        for on_y in permutations(3) {
            let (x, y) = (end("x", &rows, &on_x), end("y", &rows, &on_y));
            assert_eq!(x, y, "orders {on_x:?} and {on_y:?}: the same row stands and the same rows are set aside");
            assert_eq!(x, expected, "order {on_x:?}: the smallest content stands, the two others are kept for a person");
        }
    }
}

#[test]
fn one_content_under_two_stamps_and_another_content_end_alike_on_two_machines_in_every_order_of_arrival() {
    // Both sides of the draw: the content put twice stands, and the other content stands.
    for a_stands in [true, false] {
        let rows = ring_of_one_content_twice(a_stands);
        let [_, again, b1] = &rows;
        // One content has one place: it stands under its later stamp, or is set aside once, under its later stamp.
        let expected = if a_stands { (Some(again.clone()), vec![b1.clone()]) } else { (Some(b1.clone()), vec![again.clone()]) };
        for on_x in permutations(3) {
            for on_y in permutations(3) {
                let (x, y) = (end("x", &rows, &on_x), end("y", &rows, &on_y));
                assert_eq!(x, y, "orders {on_x:?} and {on_y:?}, a's content smaller {a_stands}: the same row stands and the same rows are set aside");
                assert_eq!(x, expected, "order {on_x:?}, a's content smaller {a_stands}");
            }
        }
    }
}

mod crash_recovery {
    use super::*;
    use crate::delete_order_tests::{mark, mark_unit, text};
    use crate::receive::Outcome;
    use crate::tests::{id, note_key, note_unit, register};
    use core_rows::store::{Batch, storage_id_draft};
    use core_secret::FileKey;
    use core_store::Store;
    use std::sync::Arc;

    // Copy::new uses the in-memory engine. Give x the same first commit on
    // disk, so dropping the receiving copy really discards all its caches.
    struct Disk(tempfile::TempDir, Arc<FileKey>);

    impl Disk {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()))
        }

        fn open(&self) -> Copy {
            let (store, mut handle) =
                Store::open(self.0.path(), self.1.clone(), "replica-test").unwrap();
            let clock = store.durable_seq();
            let kinds = register(true, false);
            handle.set_kinds(&kinds).unwrap();
            let mut x = Copy {
                me: mid("x"),
                store,
                handle,
                kinds,
                clock,
            };
            if clock == 0 {
                x.write(
                    0,
                    Batch::new().put(storage_id_draft(id("storage of x"), world("w1"))),
                );
            }
            x
        }
    }

    #[test]
    fn a_resend_across_the_compaction_boundary_fills_only_the_missing_rows() {
        let v = Vault::of(&["a", "x"]);
        let units = [
            note_unit("a", 10, "n1", "one"),
            note_unit("a", 11, "n2", "two"),
            note_unit("a", 12, "n3", "three"),
        ];
        let mut reference = Copy::new("x", true, false);
        for u in &units {
            assert_eq!(reference.take(&v, mid("a"), u).unwrap().0, Outcome::Applied);
        }
        let disk = Disk::new();
        let mut x = disk.open();
        x.take(&v, mid("a"), &units[0]).unwrap();
        x.handle.compact().unwrap();
        x.take(&v, mid("a"), &units[1]).unwrap();
        drop(x);

        let mut x = disk.open();
        for (i, expected) in [
            (1, Outcome::Unchanged),
            (2, Outcome::Applied),
            (0, Outcome::Unchanged),
        ] {
            assert_eq!(x.take(&v, mid("a"), &units[i]).unwrap(), (expected, vec![]));
        }
        drop(x);
        let x = disk.open();
        assert_eq!(x.travelling(), reference.travelling());
        assert!(set_aside_rows(&x.view()).is_empty());
    }

    #[test]
    fn replay_in_reverse_after_any_arrival_order_keeps_the_latest_stamp() {
        let v = Vault::of(&["a", "x"]);
        let units = [
            note_unit("a", 10, "n1", "old"),
            note_unit("a", 30, "n1", "newest"),
            note_unit("a", 20, "n1", "middle"),
        ];
        for order in permutations(3) {
            let mut x = Copy::new("x", true, false);
            for &i in &order {
                x.take(&v, mid("a"), &units[i]).unwrap();
            }
            assert_eq!(text(&x).as_deref(), Some("newest"), "order {order:?}");
            let before = x.travelling();
            for &i in order.iter().rev() {
                assert_eq!(
                    x.take(&v, mid("a"), &units[i]).unwrap(),
                    (Outcome::Unchanged, vec![])
                );
            }
            assert_eq!(x.travelling(), before);
        }
    }

    #[test]
    fn a_tied_stamp_converges_in_both_orders_and_replays_without_an_effect() {
        let v = Vault::of(&["a", "b", "x"]);
        let from = [mid("a"), mid("b")];
        let units = [
            note_unit("a", 10, "n1", "alpha"),
            note_unit("b", 10, "n1", "beta"),
        ];
        for order in [[0, 1], [1, 0]] {
            let mut x = Copy::new("x", true, false);
            for i in order {
                x.take(&v, from[i], &units[i]).unwrap();
            }
            let winner = x.view().get(&note_key("n1")).unwrap();
            assert_eq!(winner.stamp.machine, from[0].0.max(from[1].0));
            for i in order.into_iter().rev() {
                assert_eq!(
                    x.take(&v, from[i], &units[i]).unwrap().0,
                    Outcome::Unchanged
                );
            }
            assert_eq!(x.view().get(&note_key("n1")), Some(winner));
        }
    }

    #[test]
    fn replay_of_identity_conflicts_does_not_duplicate_the_rows_set_aside() {
        let rows = ring();
        let once = end("x", &rows, &[0, 1, 2]);
        assert_eq!(once.0.as_ref(), Some(&rows[0]));
        assert_eq!(once.1.len(), 2);
        for order in permutations(3) {
            let mut replay = order.clone();
            replay.extend(order.iter().rev());
            replay.extend(&order);
            assert_eq!(end("y", &rows, &replay), once, "order {order:?}");
        }
    }

    #[test]
    fn a_reopened_delete_mark_rejects_late_copies_but_not_a_later_rewrite() {
        let v = Vault::of(&["a", "x"]);
        let disk = Disk::new();
        let old = note_unit("a", 10, "n1", "old");
        let deleted = mark_unit("a", 20, true);
        let new = note_unit("a", 30, "n1", "new");
        let mut x = disk.open();
        x.take(&v, mid("a"), &old).unwrap();
        x.take(&v, mid("a"), &deleted).unwrap();
        let kept = mark(&x).unwrap();
        x.handle.compact().unwrap();
        drop(x);

        let mut x = disk.open();
        assert_eq!(text(&x), None);
        assert_eq!(
            x.take(&v, mid("a"), &old).unwrap_err().word,
            core_memory::words::ROW_DELETED
        );
        assert_eq!(x.take(&v, mid("a"), &new).unwrap().0, Outcome::Applied);
        assert_eq!(
            x.take(&v, mid("a"), &deleted).unwrap().0,
            Outcome::Unchanged
        );
        assert_eq!(
            x.take(&v, mid("a"), &old).unwrap_err().word,
            core_memory::words::ROW_DELETED
        );
        drop(x);
        let x = disk.open();
        assert_eq!(text(&x).as_deref(), Some("new"));
        assert_eq!(mark(&x), Some(kept));
    }
}
