//! "A floor only grows" across an UNKNOWN reading of a source (the second readings of the second and third fan-out
//! runs; the lead's ruling: unknown stays unknown until the row is written again from one known state, AT THE SAME
//! KEY). The highest band a row ever read a source at is kept beside an unknown reading, so a later write that reads
//! the source in one known state at one place opens the row again, at that band or the later one, whichever is higher.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, whole};
use core_memory::*;
use core_rows::memory::NewEntity;
use core_rows::scope::{Moment, Place, Window, level};
use core_memory::stored::Body;
use core_rows::store::{Draft, Row, RowKey, Stamp, View};
use core_scope::{ScopeValue, Sight};

fn elsewhere() -> Place {
    Place::whole_world(id("another world"))
}
/// A reader of both places up to `floor`.
pub(super) fn reader(floor: u8) -> ScopeValue {
    let sight = |place| Sight { place, window: Window::ALWAYS, floor };
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![sight(whole()), sight(elsewhere())] }
}
pub(super) fn note(band: u8, place: Place) -> NewEntity {
    NewEntity { level: band, place, ..page("act-1/note", Some("the heron stands"), vec![]) }
}
pub(super) fn put(v: &mut Vault, at: u64, new: NewEntity) -> RowKey {
    let (eid, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(at), new).expect("the entity is put");
    v.apply(&human(at), batch);
    entity_key(eid)
}
pub(super) fn put_card(v: &mut Vault, at: u64, card: &RowKey, from: &[RowKey]) {
    let draft = Draft::of(card.clone(), card_kind().name, whole(), &"a card of the note".to_string());
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &card_kind(), &human(at), draft, from).expect("the card is put");
    v.apply(&human(at), batch);
}
pub(super) fn card_shown_to(v: &Vault, card: &RowKey, to: &ScopeValue) -> bool {
    let row = v.view().get(card).expect("the card stands");
    plain_row_shown_to(&v.view(), &card_kind(), card, &row, [to])
}
pub(super) fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name)
}

/// The first case of the reading: a source is moved to another place and its band lowered. The row written again
/// from it names the source in ONE known state at ONE place, so it is read again at its steady key: at the source's
/// new place, and at the HIGHER of the two bands, so the reader the older reading refused is still refused.
#[test]
fn a_row_over_a_source_that_moved_to_another_place_is_read_again_when_written_again_at_the_higher_band() {
    let mut v = Vault::new();
    let n = put(&mut v, 10, note(level::RESTRICTED, whole()));
    let c = card(b"card-of-the-moved-note");
    put_card(&mut v, 20, &c, &[n.clone()]);
    let (sees_restricted, sees_sensitive) = (reader(level::RESTRICTED), reader(level::SENSITIVE));
    assert!(card_shown_to(&v, &c, &sees_restricted) && !card_shown_to(&v, &c, &sees_sensitive));

    assert_eq!(put(&mut v, 30, note(level::SENSITIVE, elsewhere())), n, "the note is put again at another place and a lower band");
    for at in [40, 50] {
        put_card(&mut v, at, &c, &[n.clone()]);
        assert_eq!(lineage_of(&v.view(), &c).expect("the lineage").sources[&n], SourceMark::Seen { place: elsewhere(), written: Moment(30), level: level::RESTRICTED }, "the note as the write at {at} read it, at the higher band");
        assert!(card_shown_to(&v, &c, &sees_restricted), "the card written again at {at} is read at its own key, with no new key");
        assert!(!card_shown_to(&v, &c, &sees_sensitive), "and not by the reader the older reading refused");
        let only_the_old_place = ScopeValue { sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::RESTRICTED }], ..reader(level::RESTRICTED) };
        assert!(!card_shown_to(&v, &c, &only_the_old_place), "nor by a reader who does not reach the place the note sits at now");
    }
}

/// The second case of the reading: ONE write names the source in two states (the note as it stands, and a summary
/// whose words came from the note as it stood). No one reading stands for both, so the row is closed, to the Owner
/// too. It is NOT closed for good: written again from the note alone, in one known state, it opens at its steady
/// key, at the higher of the bands it ever read the note at, though the note's band was lowered in between.
#[test]
fn a_row_one_write_made_from_a_source_in_two_states_opens_when_written_again_from_one_at_the_higher_band() {
    let mut v = Vault::new();
    let n = put(&mut v, 10, note(level::RESTRICTED, whole()));
    let d = put(&mut v, 15, page("act-2/summary", None, vec![n.clone()]));
    let c = card(b"card-of-both");
    put_card(&mut v, 20, &c, &[n.clone()]);
    let (sees_restricted, sees_sensitive) = (reader(level::RESTRICTED), reader(level::SENSITIVE));
    assert!(card_shown_to(&v, &c, &sees_restricted) && !card_shown_to(&v, &c, &sees_sensitive));

    put(&mut v, 30, note(level::SENSITIVE, whole()));
    put_card(&mut v, 40, &c, &[n.clone(), d.clone()]);
    let closed = lineage_of(&v.view(), &c).expect("the lineage");
    assert_eq!(closed.sources[&n], SourceMark::Unknown, "the note as it stands and as the summary read it: two states");
    assert_eq!(closed.kept_levels.get(&n), Some(&level::RESTRICTED), "the highest band the row read the note at is kept beside the unknown reading");
    for to in [&sees_sensitive, &sees_restricted, &reader(level::SEALED)] {
        assert!(!card_shown_to(&v, &c, to), "the card made from two states of the note is read by no one");
    }
    for at in [50, 60] {
        put_card(&mut v, at, &c, &[n.clone()]);
        assert!(card_shown_to(&v, &c, &sees_restricted), "written again at {at} from the note alone, the card opens at its own key");
        assert!(!card_shown_to(&v, &c, &sees_sensitive), "at the higher band: the reader the older reading refused stays out");
    }
    let open = lineage_of(&v.view(), &c).expect("the lineage");
    assert_eq!(open.sources[&n], SourceMark::Seen { place: whole(), written: Moment(30), level: level::RESTRICTED });
    assert!(open.kept_levels.is_empty() && !open.sources.contains_key(&d), "nothing is kept beside a known reading, and a source not named again is shed (need CHID-N8)");

    // A row made anew from two states is closed the same way and opens the same way: the band is kept from its first write.
    let anew = card(b"card-of-both/2");
    put_card(&mut v, 70, &anew, &[n.clone(), d.clone()]);
    assert!(!card_shown_to(&v, &anew, &sees_restricted));
    put_card(&mut v, 80, &anew, &[n.clone()]);
    assert!(card_shown_to(&v, &anew, &sees_restricted) && !card_shown_to(&v, &anew, &sees_sensitive), "the summary read the note at the higher band, and that band stands");
}

/// For Replica (its note fo-replica-11): a lineage grown by another keeps its OWN reading of a source both name,
/// gains the sources only the other names, and keeps the stronger seal. Nothing is taken off either.
#[test]
fn a_lineage_grown_by_another_keeps_its_own_readings_and_gains_the_others_sources() {
    let (shared, only_held, only_carried) = (card(b"shared"), card(b"held"), card(b"carried"));
    let seen = |at: u64| SourceMark::Seen { place: whole(), written: Moment(at), level: level::PRIVATE };
    let held = Lineage { written_from: [shared.clone()].into(), sources: [(shared.clone(), seen(10)), (only_held.clone(), seen(11))].into(), ..Lineage::default() };
    let carried = Lineage { written_from: [only_carried.clone()].into(), sources: [(shared.clone(), SourceMark::Unknown), (only_carried.clone(), seen(12))].into(), sealed: Some(SealCause::SourceRedacted), ..Lineage::default() };
    let grown = held.clone().grown_by(carried.clone());
    assert_eq!(grown.sources, [(shared.clone(), seen(10)), (only_held, seen(11)), (only_carried.clone(), seen(12))].into(), "its own reading of the shared source, and every source of both");
    assert_eq!(grown.written_from, [shared.clone(), only_carried].into());
    assert_eq!(grown.sealed, Some(SealCause::SourceRedacted), "the seal of either stands");
    assert_eq!(carried.grown_by(held).sources[&shared], SourceMark::Unknown, "the other way round, the other's reading is the one kept");
}

/// No stored byte of a lineage of today changes: a lineage with no kept level is written as it was before the
/// field (its three parts and nothing after them), bytes written before the field read back, and a kept level
/// is written and reads back.
#[test]
fn a_lineage_with_no_kept_level_keeps_its_stored_bytes_and_a_kept_level_reads_back() {
    let n = card(b"n");
    let plain = Lineage { written_from: [n.clone()].into(), sources: [(n.clone(), SourceMark::Unknown)].into(), sealed: Some(SealCause::SourceRedacted), ..Lineage::default() };
    let before = core_memory::stored::bytes(&(&plain.written_from, &plain.sources, &plain.sealed));
    assert_eq!(core_memory::stored::bytes(&plain), before, "the three parts as before the field, and nothing after them");
    let read = |bytes: Vec<u8>| Row::new(core_memory::shapes::KIND_LINEAGE, whole(), Stamp { who: id("a"), when: Moment(1), basis: id("act"), machine: id("m") }, bytes).body::<Lineage>();
    assert_eq!(read(before), Some(plain.clone()), "a lineage written before the field reads, with no level kept");
    let kept = Lineage { kept_levels: [(n, level::RESTRICTED)].into(), ..plain };
    assert_eq!(read(core_memory::stored::bytes(&kept)), Some(kept), "a kept level is written and reads back");
}

/// For Replica: `Lineage::join` is THE rule for two writes of one row, wherever they were made. Of a source both
/// read, the LATER write's place and moment stand, at the higher of the two levels; a source only the older write
/// read stays as it was read; an unknown reading of the older write is replaced by the later known one, no lower
/// than the level kept beside it; every direct source and the seal of either stay.
#[test]
fn the_join_of_two_writes_of_one_row_keeps_the_later_writes_moment_at_the_higher_level() {
    let (both, only_older, was_unknown) = (card(b"both"), card(b"older"), card(b"unknown"));
    let seen = |at: u64, band: u8| SourceMark::Seen { place: whole(), written: Moment(at), level: band };
    let older = Lineage {
        written_from: [both.clone(), only_older.clone()].into(),
        sources: [(both.clone(), seen(10, level::RESTRICTED)), (only_older.clone(), seen(11, level::PRIVATE)), (was_unknown.clone(), SourceMark::Unknown)].into(),
        sealed: Some(SealCause::SourceRedacted),
        kept_levels: [(was_unknown.clone(), level::RESTRICTED)].into(),
    };
    let mut later = Lineage { written_from: [both.clone()].into(), sources: [(both.clone(), seen(30, level::SENSITIVE)), (was_unknown.clone(), seen(31, level::PRIVATE))].into(), ..Lineage::default() };
    later.join(older);
    assert_eq!(later.sources, [(both.clone(), seen(30, level::RESTRICTED)), (only_older.clone(), seen(11, level::PRIVATE)), (was_unknown, seen(31, level::RESTRICTED))].into());
    assert_eq!(later.written_from, [both, only_older].into());
    assert!(later.kept_levels.is_empty() && later.sealed == Some(SealCause::SourceRedacted));
}
