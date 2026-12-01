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

/// The promise "the readers of something made from several sources are those who may read all of them" for a pack
/// that keeps a derived row fresh: a summary (an entity) and a card (a row of a plain table) written again from a
/// note that was saved again are read by the note's readers, and still by no one below the note's band.
#[test]
fn a_row_derived_again_after_its_source_was_rewritten_is_read_by_the_readers_of_its_sources() {
    let mut v = Vault::new();
    let n = put(&mut v, 10, note("the heron stands"));
    let summary = || page("act-2/summary", None, vec![entity_key(entity_id(&page_kind().name, b"act-1/note"))]);
    let d = put(&mut v, 20, summary());
    let card = RowKey::new(card_kind().table, &b"card-of-the-note"[..]);
    put_card(&mut v, 21, &card, &[n.clone()]);
    let (owner, sees_the_note, below_the_note) = (reader(level::SEALED), reader(level::SENSITIVE), reader(level::PRIVATE));
    assert!(read_row(&v.view(), &sees_the_note, &d).is_some() && card_shown_to(&v, &card, &sees_the_note));

    // The note is saved again (a new stamp), then each derived row is written again from it.
    put(&mut v, 30, note("the heron flew"));
    assert_eq!(put(&mut v, 40, summary()), d);
    put_card(&mut v, 41, &card, &[n.clone()]);

    for to in [&owner, &sees_the_note] {
        assert!(read_row(&v.view(), to, &d).is_some(), "the summary written again is read by a reader of the note");
        assert!(card_shown_to(&v, &card, to), "and so is the card written again");
    }
    assert!(read_row(&v.view(), &below_the_note, &d).is_none() && !card_shown_to(&v, &card, &below_the_note), "the note's band still withholds both");
    let SourceMark::Seen { written, .. } = lineage_of(&v.view(), &d).expect("the lineage").sources[&n] else { panic!("the note was read") };
    assert_eq!(written, Moment(30), "the lineage holds the note as the later write read it");
    assert!(erase_statement(&v.view(), &n).keys().contains(&d), "the source stays on the lineage: an erase of the note reaches the summary");
}

/// Where ONE write reads one source in two states (the note as it stands, and an older summary whose words came from
/// the note as it stood), the row is read by no one, as before: one reading cannot stand for both. It is no longer
/// lost for good: written again from a summary that was itself written again, it is read by the note's readers.
#[test]
fn a_row_made_from_a_source_in_two_states_is_closed_and_opens_when_written_again_from_one_state() {
    let mut v = Vault::new();
    let n = put(&mut v, 10, note("the heron stands"));
    let summary = |n: &RowKey| page("act-2/summary", None, vec![n.clone()]);
    let d = put(&mut v, 20, summary(&n));
    put(&mut v, 30, note("the heron flew"));
    let card = RowKey::new(card_kind().table, &b"card-of-both"[..]);
    put_card(&mut v, 40, &card, &[n.clone(), d.clone()]);
    assert!(!card_shown_to(&v, &card, &reader(level::SEALED)), "made from the note now and from words of the note as it stood: unproved");

    put(&mut v, 50, summary(&n));
    put_card(&mut v, 60, &card, &[n.clone(), d.clone()]);
    assert!(card_shown_to(&v, &card, &reader(level::SENSITIVE)), "written again from one state of the note, it is read by the note's readers");
    assert!(!card_shown_to(&v, &card, &reader(level::PRIVATE)));
}
