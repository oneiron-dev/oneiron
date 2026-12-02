//! The erase's word (`memory.row_erased`) is given only where the caller could see the erased row: a row of its
//! own kinds, at a place its judged place holds (the chief's ruling of 2 Dec 2026). Anywhere else the one word.

use super::body_moves::{Vault, card_kind, human, id, whole};
use super::third_reading::{card, card_draft, record_at, room};
use core_base::register::Name;
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::RowKey;

/// A reader whose one sight holds `place` over every moment at the sealed band: the Owner's sight there
/// (`could_see_erased`).
fn sees(place: Place) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place, window: Window::ALWAYS, floor: level::SEALED }] }
}

/// A vault with one card put from a record of the room and then erased: its key is closed for good.
fn erased_card() -> (Vault, RowKey, RowKey) {
    let mut v = Vault::new();
    let inside = record_at(&mut v, room(), "said in the room", "act-1/1");
    let erased = card("erased");
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &card_kind(), &human(20), card_draft(&erased), &[inside.clone()]).expect("the row is put");
    v.apply(&human(20), batch);
    let (_, batch) = erase_taken(&v.view(), &human(21), &erased).expect("the erase");
    v.apply(&human(21), batch);
    (v, inside, erased)
}

/// The promise: a reader whose judged place holds the whole world the erase mark keeps, putting a row of its pack's
/// own kind at the erased key, is told the key is closed for good; a reader of one room is answered the one word.
#[test]
fn an_erased_key_of_the_packs_own_kind_answers_the_erases_word_only_to_a_reader_whose_place_holds_it() {
    let (v, inside, erased) = erased_card();
    let vault = v.view();
    let asks = |reader: ScopeValue| {
        let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader), SideRows(&vault), Name::new("test"));
        door.put_table_row(&vault, &card_kind(), &human(30), card_draft(&erased), &[inside.clone()]).err().map(|refused| refused.word)
    };
    assert_eq!(asks(sees(whole())), Some(w::ROW_ERASED));
    assert_eq!(asks(sees(room())), Some(w::NOT_SHOWN));
}

/// The door (the walk of the second reading), with the judgement both doors hand in (`could_see_erased`): an erased
/// row of pack A's kind, and pack B asks to make a row of its own kind at that key. The kind the mark keeps is not B's, so B is answered the one word, as for a row that
/// stands unseen, whatever place it holds; A, at the whole world, is told the key is closed.
#[test]
fn an_erased_row_of_another_packs_kind_answers_the_one_word_at_its_key() {
    let (v, _, erased) = erased_card();
    let vault = v.view();
    let word_for = |pack: Name| {
        closed_by_a_mark_for(SideRows(&vault), &erased, &|kind, place| could_see_erased(&sees(whole()), &pack, kind, place)).map(|refused| refused.word)
    };
    assert_eq!(word_for(Name::new("another")), Some(w::NOT_SHOWN));
    assert_eq!(word_for(Name::new("test")), Some(w::ROW_ERASED));
    assert_eq!(closed_by_a_mark_for(SideRows(&vault), &card("never put"), &|_, _| true), None, "a key no mark closes is not refused");
}

fn sight(floor: u8, window: Window) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window, floor }] }
}

/// The promise judged by the moment the row was WRITTEN and its band (MED 5 of c-memory-8's reading): the mark keeps
/// neither, so only a reader who would have been shown the row whenever it was written and however it was stamped
/// is told of the erase. A whole-world reader whose floor is below the sealed band, or whose window began after the
/// start, is answered the one word, as for a row that stands unseen; the Owner's sight is told the key is closed. The
/// batch form answers the same.
#[test]
fn an_erased_key_answers_the_erases_word_only_to_a_reader_who_would_see_it_at_any_moment_and_band() {
    let (mut v, _, erased) = erased_card();
    let fresh = super::body_moves::record(&mut v, 600, "said after the erase, seen by every reader here", "act-9/1");
    let vault = v.view();
    let door = |reader: ScopeValue| ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader), SideRows(&vault), Name::new("test"));
    let single = |reader: ScopeValue| door(reader).put_table_row(&vault, &card_kind(), &human(700), card_draft(&erased), &[fresh.clone()]).err().map(|refused| refused.word);
    let batched = |reader: ScopeValue| door(reader).put_table_row_in_batch(&vault, &card_kind(), &human(700), card_draft(&erased), &[fresh.clone()], &core_rows::store::Batch::new()).err().map(|refused| refused.word);
    let late = Window { from: Some(Moment(500)), until: None };
    for asks in [&single as &dyn Fn(ScopeValue) -> Option<Name>, &batched] {
        assert_eq!(asks(sight(level::RESTRICTED, Window::ALWAYS)), Some(w::NOT_SHOWN), "a floor below the sealed band the mark cannot rule out");
        assert_eq!(asks(sight(level::SEALED, late)), Some(w::NOT_SHOWN), "a window that began after the row was written");
        assert_eq!(asks(sight(level::SEALED, Window::ALWAYS)), Some(w::ROW_ERASED), "the Owner's sight");
    }
}
