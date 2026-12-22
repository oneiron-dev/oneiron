//! Three things the joins lean on: a body that hands the very row that stands unseen at a key, an erase of a
//! held row whose kind is not in the register in force, and the read that admits an archived row to a scope.

use super::body_moves::{Vault, card_kind, human, id};
use super::third_reading::{MadeUpView, card, card_draft, record_at, room};
use core_base::register::Name;
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, RowKey, View};

/// A reader who sees one place, up to the restricted band.
fn sees(place: Place) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place, window: Window::ALWAYS, floor: level::RESTRICTED }] }
}

/// The door: whether the body's view "gives the row that stands" was judged by the row's bytes alone. A body that
/// hands those very bytes (kept from an earlier act, when its reader was shown the row) was answered a batch where
/// the row stands and its reader is not shown it, and the one word where the row was erased: the two were told
/// apart. The door judges the row that stands by its reader's sealed scope over the whole view. Since a key closed by
/// an erase is answered its own word (`memory.row_erased`), the row that stands unseen is answered the one word of a
/// row that cannot be made, and the erased key its word, whatever bytes the body hands.
#[test]
fn a_body_that_hands_the_very_row_that_stands_unseen_is_answered_as_for_an_erased_row() {
    let mut v = Vault::new();
    let inside = record_at(&mut v, room(), "said in the room", "act-1/1");
    let all = |_: &RowKey| true;
    let (seen, unseen, erased) = (card("stands"), card("stands unseen"), card("erased"));
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), card_draft(&seen), &[inside.clone()]).expect("the row is put");
    v.apply(&human(20), batch);
    // A card that names no source is read by the Owner alone (`ReaderRule::ReadersOfSources`): it has no lineage.
    v.apply(&human(20), Batch::new().put(card_draft(&unseen)).put(card_draft(&erased)));
    let very_row = v.view().get(&unseen).expect("the row stands");
    let (_, batch) = erase_taken(&v.view(), &human(21), &erased).expect("the erase");
    v.apply(&human(21), batch);

    let vault = v.view();
    let hands_the_very_row = MadeUpView(&vault, vec![(unseen.clone(), very_row.clone()), (erased.clone(), very_row)]);
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(sees(room())), SideRows(&vault), Name::new("test"));
    let asks = |key: &RowKey| door.put_table_row(&hands_the_very_row, &card_kind(), &human(30), card_draft(key), &[inside.clone()]);
    let (for_the_unseen, for_the_erased) = (asks(&unseen).err(), asks(&erased).err());
    // The row that stands unseen is answered as the erased one is, the one word of a row that cannot be made: the
    // erase's own word is given only where the reader's place holds the place the mark keeps (the whole world).
    assert_eq!(for_the_unseen.as_ref().map(|refused| (&refused.word, refused.why.as_str())), Some((&w::NOT_SHOWN, "no row can be made at this key by this reader")));
    assert_eq!(for_the_erased, for_the_unseen);
    // The row its reader is shown is rewritten as before, and the core's own move (no reader) is not narrowed.
    assert!(asks(&seen).is_ok());
    assert!(put_table_row(&vault, SideRows(&vault), &all, &card_kind(), &human(30), card_draft(&unseen), &[inside.clone()]).is_ok());
}
