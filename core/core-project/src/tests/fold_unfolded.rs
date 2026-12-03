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

/// The second reading of c-gate-23b (HIGH): the same history, but p's move to the root is signed by `bob`, who sits
/// on q's board only, so on p it counts through q (Board through a parent, `fold::rank_at`). On the paired machine
/// neither q nor p stands yet: p's move counts once q stands, and q stands under p. The fold takes the first of the
/// ring on the rows as they stand, and the passes that follow end where the first machine is.
#[test]
fn a_project_moved_out_by_its_former_parents_board_and_put_above_it_folds_on_a_paired_machine() {
    let v = Vault::new();
    let (mut a, mut b) = (Machine::new("a"), Machine::new("b"));
    let root = rooted(&v, &mut [&mut a]);
    let q = start(&v, &mut [&mut a], plan("q", &[root], None, &["bob"], &[]));
    let p = start(&v, &mut [&mut a], plan("p", &[q], None, &["cat"], &[]));
    let p_to_root = change(&v, &a, p, "bob", |r| r.seats.parents = vec![root]);
    a.apply(revise(&a.view(), &p_to_root, &v.handed()).expect("q's board moves p to the root"));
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
