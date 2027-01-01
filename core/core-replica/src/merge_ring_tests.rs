//! Immutable receipts converge by content across machines, including stamp ties and replays.
use crate::copies::travelling_version;
use crate::merge::MergeRule;
use crate::tests::{Copy, RECEIPT, Vault, mid, permutations, row_by, set_aside_rows, world};
use crate::unit::{CarriedRow, Unit};
use core_rows::store::{Row, RowKey, View};

// Place B between A's two writes by content for the three-content case, and by
// stamped version for both orders of the repeated-content case.
fn ring(repeated_wins: Option<bool>) -> [Row; 3] {
    let receipt = |m, t, value: &str| row_by(m, t, RECEIPT, world("w1"), value);
    let (first, other, last) = if repeated_wins.is_some() { (10, 15, 20) } else { (1, 1, 2) };
    (0..=u8::MAX)
        .find_map(|sample| {
            let a = receipt("a", first, &format!("first {sample}"));
            let b = receipt("b", other, &format!("other {sample}"));
            let again = if repeated_wins.is_some() {
                receipt("a", last, &format!("first {sample}"))
            } else {
                receipt("a", last, &format!("last {sample}"))
            };
            let a_first = travelling_version(&a) < travelling_version(&b);
            let fits = match repeated_wins {
                None => a_first && travelling_version(&b) < travelling_version(&again),
                Some(wins) => {
                    wins == a_first && a.version() < b.version() && b.version() < again.version()
                }
            };
            fits.then_some([a, again, b])
        })
        .expect("a receipt history with interleaved version order")
}

#[test]
fn every_order_and_replay_keeps_the_same_receipt_and_one_copy_of_each_other_content() {
    let v = Vault::of(&["a", "b", "x", "y"]);
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    for repeated_wins in [None, Some(true), Some(false)] {
        let rows = ring(repeated_wins);
        let (winner, mut rest) = match repeated_wins {
            None => (&rows[0], vec![rows[1].clone(), rows[2].clone()]),
            Some(true) => (&rows[1], vec![rows[2].clone()]),
            Some(false) => (&rows[2], vec![rows[1].clone()]),
        };
        rest.sort_by_key(Row::version);
        let units = rows.each_ref().map(|r| {
            Unit::Row(CarriedRow::new(
                key.clone(),
                r.clone(),
                MergeRule::ByIdentity,
                vec![],
            ))
        });
        for order in permutations(3) {
            for machine in ["x", "y"] {
                let mut c = Copy::new(machine, true, false);
                for pass in [
                    order.clone(),
                    order.iter().copied().rev().collect(),
                    order.clone(),
                ] {
                    for i in pass {
                        c.take(&v, mid(["a", "a", "b"][i]), &units[i]).unwrap();
                    }
                    let mut aside: Vec<_> = set_aside_rows(&c.view())
                        .into_iter()
                        .map(|(_, s)| {
                            assert_eq!(s.key, key);
                            s.row
                        })
                        .collect();
                    aside.sort_by_key(Row::version);
                    assert_eq!(c.view().get(&key).as_ref(), Some(winner), "{order:?}");
                    assert_eq!(aside, rest, "{order:?}");
                }
            }
        }
    }
}

mod crash_recovery {
    use super::*;
    use crate::delete_order_tests::{mark, mark_unit, text};
    use crate::receive::Outcome;
    use crate::tests::{note_key, note_unit, register};
    use core_secret::FileKey;
    use core_store::Store;
    use std::sync::Arc;

    struct Disk(tempfile::TempDir, Arc<FileKey>);

    impl Disk {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()))
        }

        fn open(&self) -> Copy {
            let disk = Store::open(self.0.path(), self.1.clone(), "replica-test").unwrap();
            Copy::open("x", register(true, false), disk)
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
    fn latest_write_survives_replay_in_reverse_including_ties() {
        let v = Vault::of(&["a", "b", "x"]);
        for writes in [
            vec![("a", 10, "old"), ("a", 30, "newest"), ("a", 20, "middle")],
            vec![("a", 10, "alpha"), ("b", 10, "beta")],
        ] {
            let units: Vec<_> = writes
                .iter()
                .map(|&(m, t, body)| (mid(m), note_unit(m, t, "n1", body)))
                .collect();
            let &(writer, at, body) = writes.iter().max_by_key(|&&(m, t, _)| (t, mid(m))).unwrap();
            let winner = row_by(writer, at, crate::tests::NOTE, world("w1"), body);
            for order in permutations(units.len()) {
                let mut x = Copy::new("x", true, false);
                for &i in &order {
                    x.take(&v, units[i].0, &units[i].1).unwrap();
                }
                assert_eq!(
                    x.view().get(&note_key("n1")).as_ref(),
                    Some(&winner),
                    "{order:?}"
                );
                let before = x.travelling();
                for &i in order.iter().rev() {
                    let (from, unit) = &units[i];
                    assert_eq!(
                        x.take(&v, *from, unit).unwrap(),
                        (Outcome::Unchanged, vec![])
                    );
                }
                assert_eq!(x.travelling(), before);
            }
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
