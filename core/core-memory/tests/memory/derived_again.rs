//! A derived row written AGAIN after its source was written again (the core audit of 2 Dec 2026, memory finding 6):
//! the later write gives the row its words whole, so the row is judged by the source as that write read it, and is
//! read by the readers of its sources, not by no one.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, whole};
use core_memory::*;
use core_rows::memory::NewEntity;
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{Draft, RowKey, View};
use core_scope::{ScopeValue, Sight};

fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
fn note(document: &str) -> NewEntity {
    NewEntity { level: level::SENSITIVE, ..page("act-1/note", Some(document), vec![]) }
}
fn put(v: &mut Vault, at: u64, new: NewEntity) -> RowKey {
    let (eid, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(at), new).expect("the entity is put");
    v.apply(&human(at), batch);
    entity_key(eid)
}
fn put_card(v: &mut Vault, at: u64, card: &RowKey, from: &[RowKey]) {
    let draft = Draft::of(card.clone(), card_kind().name, whole(), &"a card of the note".to_string());
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &card_kind(), &human(at), draft, from).expect("the card is put");
    v.apply(&human(at), batch);
}
fn card_shown_to(v: &Vault, card: &RowKey, to: &ScopeValue) -> bool {
    let row = v.view().get(card).expect("the card stands");
    plain_row_shown_to(&v.view(), &card_kind(), card, &row, [to])
}

/// The promise "a floor only grows", for a row written again (the second reading of 2 Dec 2026, MED 2): the band of
/// a source is lowered between two writes of a row made from it, and the row written again, once and twice, stays
/// closed to the reader the older reading refused. A source whose band was RAISED closes the row to the reader the
/// later reading refuses.
#[test]
fn a_row_written_again_after_its_sources_band_was_lowered_does_not_open_to_a_reader_the_older_reading_refused() {
    let at_band = |band: u8, document: &str| NewEntity { level: band, ..note(document) };
    let (sees_restricted, sees_sensitive) = (reader(level::RESTRICTED), reader(level::SENSITIVE));
    let card = RowKey::new(card_kind().table, &b"card-of-the-note"[..]);

    let mut v = Vault::new();
    let n = put(&mut v, 10, at_band(level::RESTRICTED, "the heron stands"));
    put_card(&mut v, 20, &card, &[n.clone()]);
    assert!(card_shown_to(&v, &card, &sees_restricted) && !card_shown_to(&v, &card, &sees_sensitive));
    // The note is saved again at a lower band; the card is written again from it, and once more.
    put(&mut v, 30, at_band(level::SENSITIVE, "the heron flew"));
    assert!(read_row(&v.view(), &sees_sensitive, &n).is_some(), "the note itself is now read at the lower band");
    for at in [40, 50] {
        put_card(&mut v, at, &card, &[n.clone()]);
        assert!(!card_shown_to(&v, &card, &sees_sensitive), "the card written again at {at} is not opened by its writer's word");
        assert!(card_shown_to(&v, &card, &sees_restricted), "and is still read where the older reading admitted");
    }
    let SourceMark::Seen { written, level, .. } = lineage_of(&v.view(), &card).expect("the lineage").sources[&n] else { panic!("the note was read") };
    assert_eq!((written, level), (Moment(30), level::RESTRICTED), "the later moment at the higher of the two bands");

    // Raised: the later, stricter reading stands.
    let mut v = Vault::new();
    let n = put(&mut v, 10, at_band(level::SENSITIVE, "the heron stands"));
    put_card(&mut v, 20, &card, &[n.clone()]);
    assert!(card_shown_to(&v, &card, &sees_sensitive));
    put(&mut v, 30, at_band(level::RESTRICTED, "the heron is counted"));
    put_card(&mut v, 40, &card, &[n.clone()]);
    assert!(!card_shown_to(&v, &card, &sees_sensitive) && card_shown_to(&v, &card, &sees_restricted), "a raised band closes the card written again to the reader it now refuses");
}
