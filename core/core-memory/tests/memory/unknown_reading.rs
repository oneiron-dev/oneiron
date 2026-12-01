//! "A floor only grows" after an UNKNOWN reading of a source (the second reading of the second fan-out run, MED 2;
//! the lead's ruling: unknown stays unknown). A reading that is unknown has lost the band the row was held at, so
//! no later write over the row opens it: not after its source moved to another place, not after one write read the
//! source in two states. The words open only in a row made anew, whose every source is read in one known state.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, whole};
use core_memory::*;
use core_rows::memory::NewEntity;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{Draft, RowKey, View};
use core_scope::{ScopeValue, Sight};

fn elsewhere() -> Place {
    Place::whole_world(id("another world"))
}
/// A reader of both places up to `floor`.
fn reader(floor: u8) -> ScopeValue {
    let sight = |place| Sight { place, window: Window::ALWAYS, floor };
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![sight(whole()), sight(elsewhere())] }
}
fn note(band: u8, place: Place) -> NewEntity {
    NewEntity { level: band, place, ..page("act-1/note", Some("the heron stands"), vec![]) }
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
fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name)
}

/// The first case of the reading: a source is moved to another place and its band lowered. The row written again
/// reads it at two places (unknown), and written again a second time, from one known state, it stays closed: the
/// band the first reading held is gone with the unknown reading, so no write over the row may open it.
#[test]
fn a_row_over_a_source_that_moved_to_another_place_stays_closed_however_often_it_is_written_again() {
    let mut v = Vault::new();
    let n = put(&mut v, 10, note(level::RESTRICTED, whole()));
    let c = card(b"card-of-the-moved-note");
    put_card(&mut v, 20, &c, &[n.clone()]);
    let (sees_restricted, sees_sensitive) = (reader(level::RESTRICTED), reader(level::SENSITIVE));
    assert!(card_shown_to(&v, &c, &sees_restricted) && !card_shown_to(&v, &c, &sees_sensitive));

    assert_eq!(put(&mut v, 30, note(level::SENSITIVE, elsewhere())), n, "the note is put again at another place and a lower band");
    for at in [40, 50, 60] {
        put_card(&mut v, at, &c, &[n.clone()]);
        assert_eq!(lineage_of(&v.view(), &c).expect("the lineage").sources[&n], SourceMark::Unknown, "after the write at {at} the note's reading is unknown");
        for to in [&sees_sensitive, &sees_restricted, &reader(level::SEALED)] {
            assert!(!card_shown_to(&v, &c, to), "the card written again at {at} opens to no one");
        }
    }
    // Its words open in a row made anew, read from the note as it stands, in one known state.
    let anew = card(b"card-of-the-moved-note/2");
    put_card(&mut v, 70, &anew, &[n.clone()]);
    assert!(card_shown_to(&v, &anew, &sees_sensitive), "a row made anew is read by the readers of the note as it stands");
}

/// The second case of the reading: ONE write names the source in two states (the note as it stands, and a summary
/// whose words came from the note as it stood). The row is closed, and stays closed when it is written again from
/// the note alone after the note's band was lowered: the reader the first reading refused is not let in.
#[test]
fn a_row_one_write_made_from_a_source_in_two_states_stays_closed_when_written_again_from_one() {
    let mut v = Vault::new();
    let n = put(&mut v, 10, note(level::RESTRICTED, whole()));
    let d = put(&mut v, 15, page("act-2/summary", None, vec![n.clone()]));
    let c = card(b"card-of-both");
    put_card(&mut v, 20, &c, &[n.clone()]);
    let (sees_restricted, sees_sensitive) = (reader(level::RESTRICTED), reader(level::SENSITIVE));
    assert!(card_shown_to(&v, &c, &sees_restricted) && !card_shown_to(&v, &c, &sees_sensitive));

    put(&mut v, 30, note(level::SENSITIVE, whole()));
    put_card(&mut v, 40, &c, &[n.clone(), d.clone()]);
    assert_eq!(lineage_of(&v.view(), &c).expect("the lineage").sources[&n], SourceMark::Unknown, "the note as it stands and as the summary read it: two states");
    for at in [50, 60] {
        put_card(&mut v, at, &c, &[n.clone()]);
        for to in [&sees_sensitive, &sees_restricted] {
            assert!(!card_shown_to(&v, &c, to), "written again at {at} from the note alone, the card opens to no one");
        }
    }
}

/// For Replica (its note fo-replica-11): a lineage grown by another keeps its OWN reading of a source both name,
/// gains the sources only the other names, and keeps the stronger seal. Nothing is taken off either.
#[test]
fn a_lineage_grown_by_another_keeps_its_own_readings_and_gains_the_others_sources() {
    let (shared, only_held, only_carried) = (card(b"shared"), card(b"held"), card(b"carried"));
    let seen = |at: u64| SourceMark::Seen { place: whole(), written: Moment(at), level: level::PRIVATE };
    let held = Lineage { written_from: [shared.clone()].into(), sources: [(shared.clone(), seen(10)), (only_held.clone(), seen(11))].into(), sealed: None };
    let carried = Lineage { written_from: [only_carried.clone()].into(), sources: [(shared.clone(), SourceMark::Unknown), (only_carried.clone(), seen(12))].into(), sealed: Some(SealCause::SourceRedacted) };
    let grown = held.clone().grown_by(carried.clone());
    assert_eq!(grown.sources, [(shared.clone(), seen(10)), (only_held, seen(11)), (only_carried.clone(), seen(12))].into(), "its own reading of the shared source, and every source of both");
    assert_eq!(grown.written_from, [shared.clone(), only_carried].into());
    assert_eq!(grown.sealed, Some(SealCause::SourceRedacted), "the seal of either stands");
    assert_eq!(carried.grown_by(held).sources[&shared], SourceMark::Unknown, "the other way round, the other's reading is the one kept");
}
