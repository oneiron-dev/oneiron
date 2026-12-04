//! Memory's put again that adds nothing to a row's lineage (need HEALTH-PUT-AGAIN) writes the row under a new stamp
//! and leaves the lineage under its older one; where that row meets another machine's write of the same row, the row
//! that stands is never left beside the other write's lineage alone: the lineage beside it is its own write's,
//! whatever the two stamps say, so an erase of any source of the words that stand takes it.

use crate::behind::units_for_peer;
use crate::tests::{Copy, NOTE, Vault, memo, mid, note_key, pack_kinds, world};
use core_memory::{SideRows, erase_statement, lineage_of, put_table_row};
use core_rows::store::{Draft, KindDecl, RowKey, View};

fn note_decl() -> KindDecl {
    pack_kinds().into_iter().find(|kind| kind.name == NOTE).expect("the note's kind")
}

/// A card of `c`, written at `at` from `from` by an act shown what `shown` says.
fn put_card(c: &mut Copy, at: u64, shown: &dyn Fn(&RowKey) -> bool, from: &[RowKey]) {
    let view = c.view();
    let card = Draft::of(note_key("card"), NOTE, world("w1"), &format!("numbers at {at}"));
    let batch = put_table_row(&view, SideRows(&view), shown, &note_decl(), &c.cx(at), card, from).expect("the card");
    c.write(at, batch);
}

/// A and B hold the card written from S and U. B writes it again from N alone (its lineage is N's); A writes it
/// again, later, from S by an act not shown U (the write adds nothing to its lineage, which keeps its older stamp).
/// They exchange in the order given. On both the row that stands is A's, beside A's lineage: the two machines name
/// the same sources, N (which only B's replaced write named) is not one of them, and the erase of S takes the card.
fn two_writes_meet(a_first: bool) {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    let mut sources = Vec::new();
    for (at, origin) in [(1, "s"), (2, "u"), (3, "n")] {
        let (key, batch) = memo(&a, at, origin, &format!("the memo {origin}"));
        a.write(at, batch);
        sources.push(key);
    }
    let [s, u, n] = [sources[0].clone(), sources[1].clone(), sources[2].clone()];
    put_card(&mut a, 10, &|_| true, &[s.clone(), u.clone()]);
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    put_card(&mut b, 20, &|_| true, std::slice::from_ref(&n));
    put_card(&mut a, 30, &|key: &RowKey| *key != u, std::slice::from_ref(&s));

    let from_a = |a: &Copy| units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let from_b = |b: &Copy| units_for_peer(&b.view(), &v.machines, &v.full(mid("a")), None);
    if a_first {
        b.take_all(&v, mid("a"), &from_a(&a));
        a.take_all(&v, mid("b"), &from_b(&b));
    } else {
        a.take_all(&v, mid("b"), &from_b(&b));
        b.take_all(&v, mid("a"), &from_a(&a));
    }
    for (name, c) in [("A", &a), ("B", &b)] {
        let view = c.view();
        let row = view.get(&note_key("card")).expect("the card");
        assert_eq!(row.read::<String>().as_deref(), Some("numbers at 30"), "on {name} A's later write stands");
        let lineage = lineage_of(&view, &note_key("card")).expect("the card's lineage");
        assert!([&s, &u].iter().all(|key| lineage.sources.contains_key(*key)), "on {name} the lineage names what A's words came from: {lineage:?}");
        assert!(erase_statement(&view, &s).keys().contains(&note_key("card")), "on {name} the erase of S takes the card");
        assert!(!lineage.sources.contains_key(&n), "on {name} N, which only B's replaced write named, is no source: {lineage:?}");
    }
    let sources = |c: &Copy| lineage_of(&c.view(), &note_key("card")).map(|l| l.sources);
    assert_eq!(sources(&a), sources(&b), "the two machines name the same sources");
}

#[test]
fn a_row_written_again_with_nothing_added_to_its_lineage_never_stands_beside_another_writes_lineage_alone() {
    two_writes_meet(true);
    two_writes_meet(false);
}
