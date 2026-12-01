//! A mark that keeps the name of its row's kind (need G85): the join of two marks keeps one name on
//! every machine, and a delete and an erase that arrive through `receive` take the rows written HERE
//! of the kinds the marked row's kind declares, whichever arrives first.

use crate::behind::{fresh_state_for, move_copy, take_replacement, take_replacement_with};
use crate::holding::Carriage;
use crate::life::{BehindMove, BehindState};
use crate::merge::{MergeRule, Merged, merge_rows};
use crate::tests::{Copy, MEMO, NOTE, Vault, memo, mid, note_key, register, row_by, world};
use crate::unit::{MarkUnit, Unit};
use crate::{TABLE_CONFLICT, units_for_peer};
use core_base::register::{Name, Register, RegisterBuilder};
use core_memory::shapes::TABLE_MARK;
use core_memory::{DeleteCause, Mark, PresenceState, delete, erase_taken, mark_key_of, mark_of};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use std::collections::BTreeSet;

/// The kinds of a machine that knows the pack, where a memo declares the pack's notes as erased with it.
fn kinds_in_force() -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    for d in register(true, true).iter() {
        let mut kind = d.what.clone();
        if kind.name == MEMO {
            kind.erased_with = vec![NOTE];
        }
        b.declare(&d.owner, d.name.clone(), kind).expect("a kind declared once");
    }
    b.close()
}

fn machine(name: &str) -> Copy {
    let mut c = Copy::new(name, true, true);
    c.kinds = kinds_in_force();
    c.handle.set_kinds(&c.kinds).expect("the table of kinds is kept");
    c
}

fn mark_unit(of: &Copy, marked: &RowKey) -> Unit {
    let key = mark_key_of(marked);
    let row = of.view().get(&key).expect("the sender holds the mark");
    let unit = MarkUnit::new(key, row.clone());
    if matches!(row.read::<Mark>(), Some(Mark::Erased { .. })) { Unit::EraseMark(unit) } else { Unit::DeleteMark(unit) }
}

#[test]
fn a_delete_and_an_erase_that_arrive_take_what_the_kinds_declare_in_both_orders() {
    let v = Vault::of(&["a", "b", "c"]);
    let mut a = machine("a");
    let (memo_key, batch) = memo(&a, 10, "m1", "words a person takes back");
    a.write(10, batch);
    let first = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    // C holds the memo too and never hears of A's delete: it erases the row itself.
    let mut c = machine("c");
    c.take_all(&v, mid("a"), &first);
    a.write(20, delete(&a.view(), &a.cx(20), &memo_key, DeleteCause::Asked).expect("A deletes the memo"));
    let (_, erase) = erase_taken(&c.view(), &c.cx(30), &memo_key).expect("C erases the memo");
    c.write(30, erase);
    let (deleted, erased) = (mark_unit(&a, &memo_key), mark_unit(&c, &memo_key));
    assert!(matches!(&deleted, Unit::DeleteMark(m) if m.mark.read::<Mark>().is_some_and(|m| m.kept_kind() == Some(&MEMO))), "the delete's mark keeps the kind");

    // Two machines like B: each wrote a note under the memo's key that no other machine holds.
    let pinned = RowKey::new(NOTE, [memo_key.key.as_slice(), b"/pin"].concat());
    let ends = [[&deleted, &erased], [&erased, &deleted]].map(|order| {
        let mut b = machine("b");
        b.take_all(&v, mid("a"), &first);
        let note = |key: &RowKey| Draft::of(key.clone(), NOTE, world("w1"), &"written here".to_string());
        b.write(15, Batch::new().put(note(&pinned)).put(note(&note_key("apart"))));
        for unit in order {
            b.take(&v, mid("a"), unit).expect("the mark is taken in");
        }
        let view = b.view();
        assert!(view.get(&memo_key).is_none(), "the marked row is gone");
        assert!(view.get(&pinned).is_none(), "the note written here under the memo's key went with it: the memo's kind declares it");
        assert!(view.get(&note_key("apart")).is_some(), "a note that hangs on no erased row stays");
        assert!(matches!(mark_of(&view, &memo_key), Some(Mark::Erased { kind: Some(k), .. }) if k == MEMO), "the erase's mark stands and keeps the kind");
        view.get(&mark_key_of(&memo_key))
    });
    assert_eq!(ends[0], ends[1], "both orders end in the same mark row");
}

#[test]
fn a_fresh_state_with_an_erase_takes_what_the_kinds_declare_on_the_machine_behind() {
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let mut a = machine("a");
    let (memo_key, batch) = memo(&a, 10, "m1", "erased while B was away");
    a.write(10, batch);
    let first = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let (_, erase) = erase_taken(&a.view(), &a.cx(30), &memo_key).expect("A erases the memo");
    a.write(30, erase);
    let fresh = fresh_state_for(&a.view(), mid("a"), &v.machines, &v.full(mid("b")), None).expect("the home gives a fresh state");
    // B wrote a note under the memo's key, has not sent it, and fell behind the erase.
    let pinned = RowKey::new(NOTE, [memo_key.key.as_slice(), b"/pin"].concat());
    let unsent = BTreeSet::from([pinned.clone()]);
    let behind = || {
        let mut b = machine("b");
        b.take_all(&v, mid("a"), &first);
        b.write(13, move_copy(&b.view(), mid("a"), BehindMove::Fill, BehindState::Behind, None).expect("B filled"));
        b.write(15, Batch::new().put(Draft::of(pinned.clone(), NOTE, world("w1"), &"written here".to_string())));
        b.write(57, move_copy(&b.view(), mid("a"), BehindMove::FallBehindErase, BehindState::BehindErase, None).expect("B is behind an erase"));
        b
    };
    let mut b = behind();
    let taken = take_replacement_with(&b.view(), &b.kinds, &std::collections::BTreeMap::new(), mid("a"), &Carriage::whole_vault(), &fresh, &unsent).expect("replaced");
    b.handle.apply(taken.into_change(&b.stamp(70))).expect("the replacement lands");
    assert!(b.view().get(&memo_key).is_none() && b.view().get(&pinned).is_none(), "the note written here went with the erased memo: the memo's kind declares it");
    assert!(b.view().scan(&TABLE_CONFLICT, b"").is_empty(), "and it is not kept for its writer: an erase took it");
    // The form that is handed no kinds carries the note over as a write of this machine, as before.
    let mut b = behind();
    let taken = take_replacement(&b.view(), mid("a"), &Carriage::whole_vault(), &fresh, &unsent).expect("replaced");
    b.handle.apply(taken.into_change(&b.stamp(70))).expect("the replacement lands");
    assert!(b.view().get(&pinned).is_some());
}

fn mark_row(machine: &str, at: u64, mark: &Mark) -> Row {
    let mut row = row_by(machine, at, Name::new("memory.mark"), world("w1"), "");
    row.body = postcard::to_allocvec(mark).expect("a mark encodes");
    row
}

/// What two marks of one row come to, whichever is held: the same row in both orders.
fn joined(key: &RowKey, x: &Row, y: &Row) -> Mark {
    let stands = |held: &Row, arriving: &Row| match merge_rows(MergeRule::StrongerMark, key, held, arriving).expect("two marks join") {
        Merged::Take(row) => row,
        _ => held.clone(),
    };
    let (one, other) = (stands(x, y), stands(y, x));
    assert_eq!(one, other, "the same mark row whichever is held");
    assert_eq!(stands(&one, x), one, "and the same again when one of them arrives twice");
    assert_eq!(stands(&one, y), one);
    one.read::<Mark>().expect("a mark")
}

#[test]
fn two_marks_of_one_row_keep_one_kind_on_every_machine() {
    let marked = RowKey::new(core_rows::memory::TABLE_RECORD, b"a record".to_vec());
    let key = RowKey::new(TABLE_MARK, mark_key_of(&marked).key);
    let kind = |name: &'static str| Some(Name::new(name));
    let deleted = |kind: Option<Name>| Mark::Deleted { at: Moment(5), by_retention: false, parts: Vec::new(), kind };
    let erased = |kind: Option<Name>| Mark::Erased { at: Moment(7), case: marked.clone(), stage: PresenceState::EraseBegun, detail: None, kind };

    // Two delete marks: the later one kept no kind (its machine did not hold the row).
    let both = joined(&key, &mark_row("a", 10, &deleted(kind("notes.memo"))), &mark_row("b", 20, &deleted(None)));
    assert_eq!(both.kept_kind(), kind("notes.memo").as_ref(), "the later delete mark takes the kind the earlier one kept");
    // An erase mark that kept no kind replaces a delete mark that kept one.
    let stronger = joined(&key, &mark_row("a", 10, &deleted(kind("notes.memo"))), &mark_row("b", 20, &erased(None)));
    assert!(matches!(&stronger, Mark::Erased { kind: Some(k), .. } if *k == MEMO), "the erase stands and keeps the delete's kind");
    // Two marks that keep different kinds: one fixed order picks, not which one was held.
    for (x, y) in [(erased(kind("notes.memo")), erased(kind("notes.page"))), (deleted(kind("notes.page")), erased(kind("notes.memo")))] {
        assert_eq!(joined(&key, &mark_row("a", 10, &x), &mark_row("b", 20, &y)).kept_kind(), kind("notes.page").as_ref());
    }
}
