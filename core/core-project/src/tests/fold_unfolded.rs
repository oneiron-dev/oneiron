//! Need LANE-N4: Project's state in force stays on one machine, so a machine that took in a peer's
//! revisions folds its own (`moves::fold_unfolded`), parents before children, and folds again a
//! project whose later revision arrived.

use super::*;
use core_rows::store::{RowKey, View};

/// What Replica carries from `from` to `to`: every row of Project's tables but the state in force,
/// whose kind stays on one machine (`crate::kinds`).
fn carry(from: &Machine, to: &mut Machine) {
    let mut batch = Batch::new();
    for table in [TABLE_REVISION, TABLE_CARD, TABLE_ROOT] {
        for (key, row) in from.view().scan(&table, b"") {
            batch = batch.put(Draft { key: RowKey::new(table.clone(), key), kind: row.kind.clone(), place: row.place, body: row.body.clone() });
        }
    }
    to.apply(batch);
}

/// The Gate's loop: each pass a commit of its own, until a pass folds nothing. The number of passes.
fn fold_until_none_is_left(m: &mut Machine, handed: &Handed) -> usize {
    (0..).find(|_| {
        let batch = fold_unfolded(&m.view(), handed);
        let quiet = batch.is_empty();
        if !quiet {
            m.apply(batch);
        }
        quiet
    }).expect("a pass that folds nothing")
}

#[test]
fn a_machine_that_took_in_a_peers_revisions_folds_their_state_in_force_parents_first() {
    let v = Vault::new();
    let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
    let root = rooted(&v, &mut [&mut a]);
    let x = start(&v, &mut [&mut a], plan("x", &[root], Some("lou"), &["bob"], &[]));
    let y = start(&v, &mut [&mut a], plan("y", &[x], None, &["cat"], &[]));
    // lou leads x and sits on y's board only through x: the revision counts once x stands in force.
    let add_eve = change(&v, &a, y, "lou", |r| r.seats.members.push(person("eve")));
    a.apply(revise(&a.view(), &add_eve, &v.handed()).expect("x's lead revises y"));
    assert!(read_seats(&a.view(), &y).expect("in force").members.contains(&person("eve")));

    carry(&a, &mut b);
    assert!(links(&b.view()).is_empty(), "the revisions arrived and no state in force with them");
    assert_eq!(fold_until_none_is_left(&mut b, &v.handed()), 3, "one level of the tree a pass: the root, x, then y");
    for p in [root, x, y] {
        assert_eq!(read_in_force(&b.view(), p), read_in_force(&a.view(), p), "the same state in force on both machines");
    }

    // A revision made on the first machine after the copy: the row on b is stale until b folds it again.
    let add_mia = change(&v, &a, x, "bob", |r| r.seats.members.push(person("mia")));
    a.apply(revise(&a.view(), &add_mia, &v.handed()).expect("x's board adds a member"));
    carry(&a, &mut b);
    assert!(read_in_force(&b.view(), x).is_none(), "a revision held and not folded serves nothing");
    assert_eq!(fold_until_none_is_left(&mut b, &v.handed()), 1);
    assert_eq!(read_in_force(&b.view(), x), read_in_force(&a.view(), x));
    assert!(read_seats(&b.view(), &x).expect("in force").members.contains(&person("mia")));
}
