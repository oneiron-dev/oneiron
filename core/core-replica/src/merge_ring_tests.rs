//! The rule by identity is a join over three contents (RP-10, RP-2): of the contents that arrive
//! under one identity the one with the smallest version stands on every machine and every other
//! is set aside for a person, whatever the order of arrival. The three here are the ring that a
//! rule "of one machine the later writing stands" turns into three ends: two contents of one
//! machine and one of another, the other machine's version between the two.

use crate::merge::MergeRule;
use crate::receive::set_aside_rows;
use crate::tests::{Copy, RECEIPT, Vault, mid, permutations, row_by, world};
use crate::unit::{CarriedRow, Unit};
use core_rows::store::{Row, RowKey, View};

/// Machine a's first writing, its second, and machine b's, with their versions in the ring's
/// order: a's first below b's below a's second. Drawn until that order is met.
fn ring() -> [Row; 3] {
    let draw = |n: u32| {
        let a1 = row_by("a", 1, RECEIPT, world("w1"), &format!("the first reading of a, draw {n}"));
        let a2 = row_by("a", 2, RECEIPT, world("w1"), &format!("the second reading of a, draw {n}"));
        let b1 = row_by("b", 1, RECEIPT, world("w1"), &format!("the reading of b, draw {n}"));
        (a1.version() < b1.version() && b1.version() < a2.version()).then_some([a1, a2, b1])
    };
    (0..).find_map(draw).expect("one of six orders of three hashes is met within a few draws")
}

#[test]
fn three_contents_under_one_identity_end_alike_on_two_machines_in_every_order_of_arrival() {
    let v = Vault::of(&["a", "b", "x", "y"]);
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    let rows = ring();
    let writers = ["a", "a", "b"];
    // What one machine holds after the three arrived in `order`: the standing row and the rows set aside.
    let end = |machine: &str, order: &[usize]| {
        let mut c = Copy::new(machine, true, false);
        for &i in order {
            let unit = Unit::Row(CarriedRow::new(key.clone(), rows[i].clone(), MergeRule::ByIdentity, Vec::new()));
            c.take(&v, mid(writers[i]), &unit).expect("a content of the ring is taken or set aside, never refused");
        }
        let mut aside: Vec<Row> = set_aside_rows(&c.view()).into_iter().filter(|(_, b)| b.key == key).map(|(_, b)| b.row).collect();
        aside.sort_by_key(|r| r.version());
        (c.view().get(&key), aside)
    };
    let [a1, a2, b1] = &rows;
    let expected = (Some(a1.clone()), vec![b1.clone(), a2.clone()]);
    for on_x in permutations(3) {
        for on_y in permutations(3) {
            let (x, y) = (end("x", &on_x), end("y", &on_y));
            assert_eq!(x, y, "orders {on_x:?} and {on_y:?}: the same row stands and the same rows are set aside");
            assert_eq!(x, expected, "order {on_x:?}: the smallest version stands, the two others are kept for a person");
        }
    }
}
