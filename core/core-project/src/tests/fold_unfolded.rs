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
    assert_eq!(fold_until_none_is_left(&mut b, &v.handed()), 1, "one batch, the root, x, then y each on its parents as the batch leaves them");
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

/// A paired machine took in, beside y's real rows, a forged birth of a new project q and a forged
/// revision of y naming q as its parent (Replica takes revision rows unchecked): neither counts,
/// so q folds to nothing and never holds y back.
#[test]
fn a_parent_that_folds_to_nothing_never_holds_a_child_back() {
    let v = Vault::new();
    let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
    let root = rooted(&v, &mut [&mut a]);
    let x = start(&v, &mut [&mut a], plan("x", &[root], None, &["bob"], &[]));
    let y = start(&v, &mut [&mut a], plan("y", &[x], None, &["cat"], &[]));
    carry(&a, &mut b);
    let q = ProjectId(id("q"));
    let mut birth = history(&a.view(), y).into_iter().find(|r| r.body.kind == RevisionKind::Birth).expect("y's birth");
    birth.body.project = q;
    let mut forged = change(&v, &a, y, "cat", |r| r.seats.members.push(person("eve")));
    forged.body.seats.parents.push(q);
    for r in [&birth, &forged] {
        b.apply(Batch::new().put(Draft::of(revision_key(r.body.project, r.id()), KIND_REVISION, r.body.place, r)));
    }
    fold_until_none_is_left(&mut b, &v.handed());
    assert!(read_in_force(&b.view(), q).is_none(), "nothing of q counts");
    let folded = read_in_force(&b.view(), y).expect("y folds although its forged revision names q");
    assert_eq!((folded.seats, folded.head), (read_seats(&a.view(), &y).expect("in force"), read_in_force(&a.view(), y).expect("in force").head));
}

/// lou leads x and so sits on y's board; lou's revision of y counts. Then x's board drops lou:
/// y is folded again with x as it now stands, on the first machine in the commit of x's revision,
/// and on the paired machine from the rows it took in, so both hold the same state in force of y.
#[test]
fn a_parents_change_folds_its_children_again_on_both_machines() {
    let v = Vault::new();
    let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
    let root = rooted(&v, &mut [&mut a]);
    let x = start(&v, &mut [&mut a], plan("x", &[root], Some("lou"), &["bob"], &[]));
    let y = start(&v, &mut [&mut a], plan("y", &[x], None, &["cat"], &[]));
    let add_eve = change(&v, &a, y, "lou", |r| r.seats.members.push(person("eve")));
    a.apply(revise(&a.view(), &add_eve, &v.handed()).expect("x's lead revises y"));
    let drop_lou = change(&v, &a, x, "bob", |r| r.seats.lead = None);
    a.apply(revise(&a.view(), &drop_lou, &v.handed()).expect("x's board drops its lead"));
    assert!(!read_seats(&a.view(), &y).expect("in force").members.contains(&person("eve")), "lou no longer sits on y's board through x");

    carry(&a, &mut b);
    fold_until_none_is_left(&mut b, &v.handed());
    for p in [root, x, y] {
        assert_eq!(read_in_force(&b.view(), p), read_in_force(&a.view(), p), "the same state in force on both machines");
    }
}

/// A project moved under its former child: p sat under q, p moved to the root, then q moved under
/// p (each move valid against the states in force). Both machines hold revisions in which each
/// names the other as parent; the wait reads only the parents in force, so the paired machine
/// folds p, then q under it, and holds the same states in force as the first.
#[test]
fn a_project_moved_under_its_former_child_folds_on_a_paired_machine() {
    let v = Vault::new();
    let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
    let root = rooted(&v, &mut [&mut a]);
    let q = start(&v, &mut [&mut a], plan("q", &[root], None, &["bob"], &[]));
    let p = start(&v, &mut [&mut a], plan("p", &[q], None, &["cat"], &[]));
    let p_to_root = change(&v, &a, p, "ann", |r| r.seats.parents = vec![root]);
    a.apply(revise(&a.view(), &p_to_root, &v.handed()).expect("p leaves q for the root"));
    let q_under_p = change(&v, &a, q, "ann", |r| r.seats.parents = vec![p]);
    a.apply(revise(&a.view(), &q_under_p, &v.handed()).expect("q moves under its former child"));
    assert!(fold_unfolded(&a.view(), &v.handed()).is_empty(), "the first machine's rows are its fold");

    carry(&a, &mut b);
    fold_until_none_is_left(&mut b, &v.handed());
    for project in [root, p, q] {
        assert!(read_in_force(&b.view(), project).is_some(), "every project folds on the paired machine");
        assert_eq!(read_in_force(&b.view(), project), read_in_force(&a.view(), project), "the same state in force on both machines");
    }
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

/// The second reading of c-gate-23b (HIGH): the same history, but p's move to the root is signed by `bob`, who sits
/// on q's board only, so on p it counts through q (Board through a parent, `fold::rank_at`). On the paired machine p
/// waits on q and q on p: the ring is folded at its rest, in ONE batch, to the first machine's states in force.
#[test]
fn a_project_moved_out_by_its_former_parents_board_and_put_above_it_folds_on_a_paired_machine() {
    in_both_id_orders(|p_name, q_name| {
        let v = Vault::new();
        let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
        let root = rooted(&v, &mut [&mut a]);
        let q = start(&v, &mut [&mut a], plan(q_name, &[root], None, &["bob"], &[]));
        let p = start(&v, &mut [&mut a], plan(p_name, &[q], None, &["cat"], &[]));
        let p_to_root = change(&v, &a, p, "bob", |r| r.seats.parents = vec![root]);
        a.apply(revise(&a.view(), &p_to_root, &v.handed()).expect("q's board moves p to the root"));
        let q_under_p = change(&v, &a, q, "ann", |r| r.seats.parents = vec![p]);
        a.apply(revise(&a.view(), &q_under_p, &v.handed()).expect("q moves under its former child"));
        assert!(fold_unfolded(&a.view(), &v.handed()).is_empty(), "the first machine's rows are its fold");

        carry(&a, &mut b);
        fold_once_and_hold_no_cycle(&mut b, &v.handed());
        for project in [root, p, q] {
            assert!(read_in_force(&b.view(), project).is_some(), "every project folds on the paired machine");
            assert_eq!(read_in_force(&b.view(), project), read_in_force(&a.view(), project), "the same state in force on both machines");
        }
        (p, q)
    });
}

/// The reading of c-gate-24, its first HIGH: a ring with no rest. bob on q's board moves p to the root and seats dan
/// on p's board; the Owner moves q under p; dan (Board through p) takes bob off q's board. p's move counts only while
/// bob sits on q, and dan's revision of q only while dan sits on p: every pass flips the pair. The fold ends on both
/// machines; the first keeps its rows, and the ring is left as it stands, with no cycle in force.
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
        (p, q)
    });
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
