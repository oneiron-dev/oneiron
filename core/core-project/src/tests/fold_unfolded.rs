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
            batch = batch.put(Draft { key: RowKey::new(table.clone(), key), kind: row.kind.clone(), place: row.place, body: row.body.clone(), readers: None });
        }
    }
    to.apply(batch);
}

/// Runs `history` with fresh names until it has run with p's id below q's and with p's id above q's (ruling 6 of the
/// lead: a test that draws keys runs until both sides are met). `history` returns p and q.
fn in_both_id_orders(history: impl Fn(&str, &str) -> (ProjectId, ProjectId)) {
    let mut met = BTreeSet::new();
    for n in 0..64 {
        let (p, q) = history(&format!("p{n}"), &format!("q{n}"));
        met.insert(p < q);
        if met.len() == 2 {
            return;
        }
    }
    panic!("both id orders of p and q are met");
}

/// The machine's fold ends: one pass, applied, and the next pass writes nothing; and no parent cycle stands in force.
fn fold_once_and_hold_no_cycle(m: &mut Machine, handed: &Handed) {
    let batch = fold_unfolded(&m.view(), handed);
    m.apply(batch);
    assert!(fold_unfolded(&m.view(), handed).is_empty(), "a pass on what the fold wrote writes nothing");
    let links = links(&m.view());
    for (p, link) in &links {
        assert!(crate::graph::check_no_cycle(&links, *p, &link.parents).is_ok(), "no parent cycle in force");
    }
}

/// The reading of c-gate-24, its second HIGH: the first door's history, then the Owner takes bob off q's board. bob's
/// move no longer counts, so p's fold names q and q's names p: their rest closes a cycle, and the fold writes none of
/// it (fail closed): the first machine keeps p at the root and q under p, and the paired machine serves neither.
#[test]
fn a_ring_whose_rest_closes_a_cycle_is_left_as_it_stands() {
    in_both_id_orders(|p_name, q_name| {
        let v = Vault::new();
        let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
        let root = rooted(&v, &mut [&mut a]);
        let q = start(&v, &mut [&mut a], plan(q_name, &[root], None, &["bob"], &[]));
        let p = start(&v, &mut [&mut a], plan(p_name, &[q], None, &["cat"], &[]));
        let p_to_root = change(&v, &a, p, "bob", |r| r.seats.parents = vec![root]);
        a.apply(revise(&a.view(), &p_to_root, &v.handed()).expect("q's board moves p to the root"));
        let q_under_p = change(&v, &a, q, "ann", |r| r.seats.parents = vec![p]);
        a.apply(revise(&a.view(), &q_under_p, &v.handed()).expect("the Owner moves q under p"));
        let bob_off_q = change(&v, &a, q, "ann", |r| r.seats.board.retain(|b| *b != person("bob")));
        a.apply(revise(&a.view(), &bob_off_q, &v.handed()).expect("the Owner takes bob off q's board"));

        fold_once_and_hold_no_cycle(&mut a, &v.handed());
        assert_eq!(read_seats(&a.view(), &p).map(|s| s.parents), Some(vec![root]), "p stays at the root");
        assert_eq!(read_seats(&a.view(), &q).map(|s| s.parents), Some(vec![p]), "q stays under p");
        assert!(parent_chain(&a.view(), q).is_ok(), "q's chain stands");
        carry(&a, &mut b);
        fold_once_and_hold_no_cycle(&mut b, &v.handed());
        (p, q)
    });
}

// Guards against writing a ring fold that never rests within its passes.
#[test]
fn a_ring_with_no_rest_ends_and_is_left_as_it_stands() {
    in_both_id_orders(|p_name, q_name| {
        let v = Vault::new();
        let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
        let root = rooted(&v, &mut [&mut a]);
        let q = start(&v, &mut [&mut a], plan(q_name, &[root], None, &["bob"], &[]));
        let p = start(&v, &mut [&mut a], plan(p_name, &[q], None, &["cat"], &[]));
        let p_to_root = change(&v, &a, p, "bob", |r| {
            r.seats.parents = vec![root];
            r.seats.board.push(person("dan"));
        });
        a.apply(revise(&a.view(), &p_to_root, &v.handed()).expect("q's board moves p to the root and seats dan"));
        let q_under_p = change(&v, &a, q, "ann", |r| r.seats.parents = vec![p]);
        a.apply(revise(&a.view(), &q_under_p, &v.handed()).expect("the Owner moves q under p"));
        let bob_off_q = change(&v, &a, q, "dan", |r| r.seats.board.retain(|b| *b != person("bob")));
        a.apply(revise(&a.view(), &bob_off_q, &v.handed()).expect("dan, through p, takes bob off q's board"));
        let rows: Vec<_> = [p, q].iter().map(|x| read_in_force(&a.view(), *x)).collect();

        fold_once_and_hold_no_cycle(&mut a, &v.handed());
        assert_eq!([p, q].iter().map(|x| read_in_force(&a.view(), *x)).collect::<Vec<_>>(), rows, "the first machine keeps its rows");
        carry(&a, &mut b);
        fold_once_and_hold_no_cycle(&mut b, &v.handed());
        assert_eq!([p, q].iter().map(|x| read_in_force(&b.view(), *x)).collect::<Vec<_>>(), vec![None, None], "the paired machine keeps no flipping row");
        (p, q)
    });
}
