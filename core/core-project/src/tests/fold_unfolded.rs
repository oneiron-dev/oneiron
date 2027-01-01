//! LANE-N4 leaves each replica responsible for folding its own project rows.

use super::*;
use core_rows::store::{RowKey, View};

fn copy_history(source: &Machine) -> Machine {
    let mut batch = Batch::new();
    let view = source.view();
    for table in [TABLE_REVISION, TABLE_CARD, TABLE_ROOT] {
        for (key, row) in view.scan(&table, b"") {
            let key = RowKey::new(table.clone(), key);
            batch = batch.put(Draft::new(key, row.kind.clone(), row.place, row.body.clone()));
        }
    }
    let mut replica = Machine::new("b");
    replica.apply(batch);
    replica
}

// A card's id depends on the name, proposer, recipient and time. Exchanging
// names reverses the id order without changing the history being tested.
fn ring_after_removing_bob(delegate: Option<&str>) {
    let mut orders = BTreeSet::new();
    for [parent, child] in [["p", "q"], ["q", "p"]] {
        let (v, mut a, root) = single();
        let q = start(&v, &mut [&mut a], plan(parent, &[root], None, &["bob"], &[]));
        let p = start(&v, &mut [&mut a], plan(child, &[q], None, &["cat"], &[]));
        orders.insert(p < q);
        a.edit(&v, p, "bob", |r| {
            r.seats.parents = vec![root];
            if let Some(who) = delegate {
                r.seats.board.push(person(who));
            }
        });
        a.edit(&v, q, "ann", |r| r.seats.parents = vec![p]);
        a.edit(&v, q, delegate.unwrap_or("ann"), |r| {
            r.seats.board.retain(|b| *b != person("bob"));
        });

        let rows = |m: &Machine| [p, q].map(|id| read_in_force(&m.view(), id));
        let fold = |m: &mut Machine| {
            m.apply(fold_unfolded(&m.view(), &v.handed()));
            let view = m.view();
            assert!(fold_unfolded(&view, &v.handed()).is_empty());
            for id in [root, p, q] {
                if read_in_force(&view, id).is_some() {
                    parent_chain(&view, id).expect("no cycle in force");
                }
            }
            rows(m)
        };
        let before = rows(&a);
        assert_eq!(fold(&mut a), before);
        assert_eq!(read_seats(&a.view(), &p).unwrap().parents, [root]);
        assert_eq!(read_seats(&a.view(), &q).unwrap().parents, [p]);
        let mut replica = copy_history(&a);
        assert_eq!(fold(&mut replica), [None, None]);
    }
    assert_eq!(orders.len(), 2);
}

#[test]
fn a_ring_whose_rest_closes_a_cycle_is_left_as_it_stands() {
    ring_after_removing_bob(None);
}

#[test]
fn a_ring_with_no_rest_ends_and_is_left_as_it_stands() {
    ring_after_removing_bob(Some("dan"));
}
