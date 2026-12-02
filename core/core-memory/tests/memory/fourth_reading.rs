//! The two doors the reading of the third mend found open, each proved shut: an erase of a row that is gone
//! took nothing declared when the kind its mark kept was not in the register in force, and a view of the body's
//! own making let two calls tell a row that stands unseen from one that was erased or deleted.

use super::body_moves::{Vault, card_kind, human, id};
use super::erased_with::{PERSON, declared, register, vault};
use super::third_reading::{BodysView, MadeUpView, card, card_draft, put, record_at, refusal, room, under};
use core_base::register::{Name, Refusal};
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{RowKey, View};

/// The door: an erase of a row that is GONE takes what the kind its mark KEPT declares. When the register in
/// force does not hold that kind (its pack removed, the kind renamed, a machine without the pack) nothing
/// declared was taken, and a row under the key outlived the erase. A kept kind the register does not hold
/// counts as no kind kept: what every kind of the row's table declares goes, too much rather than too little.
#[test]
fn an_erase_of_a_gone_row_takes_what_every_kind_of_its_table_declares_when_its_kept_kind_is_not_in_the_register() {
    let (mut v, r, _, _) = vault();
    let (_, batch) = delete_with(&v.view(), &register(declared()), &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    v.apply(&human(20), batch);
    assert!(matches!(mark_of(&v.view(), &r.person), Some(Mark::Deleted { kind: Some(kind), .. }) if kind == PERSON), "the mark keeps the kind");
    let late = under(&r.person, b"/late");
    put(&mut v, 21, &late);

    // The register in force when the erase is asked: the person's kind was renamed, and declares what it declared.
    let renamed = |mut kind: core_rows::store::KindDecl| {
        if kind.name == PERSON {
            kind.name = Name::new("people.human");
        }
        kind
    };
    let in_force = register(declared().into_iter().map(renamed).collect());
    assert!(in_force.get(&PERSON).is_none(), "the kept kind is not in the register");
    let (statement, batch) = erase_taken_with(&v.view(), &in_force, &human(30), &r.person).expect("the erase");
    assert!(statement.keys().contains(&late), "the row under the gone row's key is in the statement");
    v.apply(&human(30), batch);
    assert!(v.view().get(&late).is_none(), "no row under the key outlives the erase");
    assert!(v.view().get(&r.other_voiceprint).is_some(), "another person's row stays");
}

/// The door: whether a row stands at the key was asked of the view the BODY hands in. A first call with a view
/// of its own making, which gives some row at the key, was answered a batch where the row stands unseen and the
/// one word where it was erased or deleted; a second call with the true view was answered the one word for all
/// three: the two calls told "stands, not shown to me" from "erased or deleted". Whether a row stands is asked of
/// the side rows the Gate handed the door, and the body's view counts only where it gives that very row.
#[test]
fn two_calls_with_two_views_do_not_tell_a_row_that_stands_unseen_from_an_erased_or_a_deleted_one() {
    let mut v = Vault::new();
    let inside = record_at(&mut v, room(), "said in the room", "act-1/1");
    let all = |_: &RowKey| true;
    let cards = [card("stands"), card("stands unseen"), card("erased"), card("deleted"), card("stands unseen, no source")];
    for key in &cards[..4] {
        let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), card_draft(key), &[inside.clone()]).expect("the row is put");
        v.apply(&human(20), batch);
    }
    v.apply(&human(20), core_rows::store::Batch::new().put(card_draft(&cards[4])));
    let (_, batch) = erase_taken(&v.view(), &human(21), &cards[2]).expect("the erase");
    v.apply(&human(21), batch);
    let batch = delete(&v.view(), &human(22), &cards[3], DeleteCause::Asked).expect("the delete");
    v.apply(&human(22), batch);

    let vault = v.view();
    let hidden = [cards[1].clone(), cards[4].clone()];
    let true_view = BodysView(&vault, &hidden);
    // The view of the body's making: at every key it asks about, a row it holds (not the row that stands there,
    // whose bytes it was never shown).
    let a_row_it_holds = vault.get(&inside).expect("the record of the room");
    let made_up = MadeUpView(&vault, cards[1..].iter().map(|key| (key.clone(), a_row_it_holds.clone())).collect());
    let in_the_room = ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: room(), window: Window::ALWAYS, floor: level::RESTRICTED }] };
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(in_the_room), SideRows(&vault), Name::new("test"));

    let asks = |view: &dyn View| -> Vec<Refusal> { cards[1..].iter().map(|key| refusal(door.put_table_row(view, &card_kind(), &human(30), card_draft(key), &[inside.clone()]))).collect() };
    let (first_call, second_call) = (asks(&made_up), asks(&true_view));
    // The erased key (cards[2]) answers its own word in both calls (the lead's ruling of 2 Dec 2026); every other key
    // answers the one word, whatever view is handed in.
    assert_eq!(first_call[0].word, w::NOT_SHOWN);
    assert!(first_call[1].word == w::ROW_ERASED && second_call[1] == first_call[1], "{first_call:?} {second_call:?}");
    let others = |call: &Vec<Refusal>| call.iter().enumerate().filter(|(n, _)| *n != 1).map(|(_, answer)| answer.clone()).collect::<Vec<_>>();
    assert!(others(&first_call).iter().chain(&others(&second_call)).all(|answer| *answer == first_call[0]), "one answer, whatever view is handed in: {first_call:?} {second_call:?}");
    // The row its reader is given, through either view, is rewritten as before.
    assert!(door.put_table_row(&true_view, &card_kind(), &human(30), card_draft(&cards[0]), &[inside.clone()]).is_ok());
    assert!(door.put_table_row(&made_up, &card_kind(), &human(30), card_draft(&cards[0]), &[inside.clone()]).is_ok());
}
