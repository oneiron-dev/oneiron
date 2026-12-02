//! The two reads of lineage from a pack's seat (the fan-out's needs AFFECT-N2 and AFFECT-N3): the SOURCES of a row
//! the reader is shown, each by its key as far as the reader is shown it and counted where not, and the rows of the
//! pack's own kinds WRITTEN FROM a source. Both are judged over what the door's reader is shown; neither names,
//! counts or hints at a row that reader is not shown.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, record, whole};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::*;
use core_rows::memory::{MemoryCalls, SourcesOf};
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{Draft, RowKey};
use core_scope::{ScopeValue, Sight};

struct Made {
    v: Vault,
    shown_source: RowKey,
    restricted_source: RowKey,
    gone_source: RowKey,
    /// A card of the pack `test` made from all three records.
    card_of_three: RowKey,
    /// A card made from the shown record and the one deleted later.
    card_of_two: RowKey,
    /// A card that names no source, and one kept in another world.
    bare: RowKey,
    far: RowKey,
    /// An entity of the pack `test` written from the shown record.
    summary: RowKey,
}

fn made() -> Made {
    let mut v = Vault::new();
    let shown_source = record(&mut v, 10, "a public sighting", "act-1/1");
    let restricted = NewRecord { place: whole(), text: "a restricted sighting".into(), fields: Default::default(), source: Source::UserStated, level: level::RESTRICTED, written_from: vec![], origin: b"act-1/2".to_vec() };
    let (rid, batch) = put_record(&v.view(), &super::body_moves::record_kind(), &human(11), restricted).expect("the restricted record");
    v.apply(&human(11), batch);
    let restricted_source = record_key(rid);
    let gone_source = record(&mut v, 12, "a sighting that is deleted later", "act-1/3");
    let all = |_: &RowKey| true;
    let card = |name: &[u8]| RowKey::new(card_kind().table, name);
    let put_card = |v: &mut Vault, at: u64, key: &RowKey, place, from: &[RowKey]| {
        let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(at), Draft::of(key.clone(), card_kind().name, place, &"a card".to_string()), from).expect("the card");
        v.apply(&human(at), batch);
    };
    let (card_of_three, card_of_two, bare, far) = (card(b"card-of-three"), card(b"card-of-two"), card(b"card-of-nothing"), card(b"card-kept-elsewhere"));
    put_card(&mut v, 20, &card_of_three, whole(), &[shown_source.clone(), restricted_source.clone(), gone_source.clone()]);
    put_card(&mut v, 21, &card_of_two, whole(), &[shown_source.clone(), gone_source.clone()]);
    put_card(&mut v, 22, &far, core_rows::scope::Place::whole_world(id("another world")), &[shown_source.clone()]);
    v.apply(&human(23), core_rows::store::Batch::new().put(Draft::of(bare.clone(), card_kind().name, whole(), &"a card".to_string())));
    let (summary, batch) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(24), page("act-2/summary", None, vec![shown_source.clone()])).expect("the summary");
    v.apply(&human(24), batch);
    let deleted = delete(&v.view(), &human(30), &gone_source, DeleteCause::Asked).expect("the third record is deleted");
    v.apply(&human(30), deleted);
    Made { v, shown_source, restricted_source, gone_source, card_of_three, card_of_two, bare, far, summary: entity_key(summary) }
}

fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}

/// The promise of AFFECT-N2: a body reads which rows a row it is shown was written from. A source its reader is
/// shown is named by its key; one that is withheld or gone is counted and not named; a row its reader is not shown
/// answers as a key where nothing stands, whatever it names.
#[test]
fn a_body_reads_the_keys_of_the_sources_its_reader_is_shown_and_only_a_count_of_the_others() {
    let m = made();
    let view = m.v.view();
    let door = |pack: &'static str, floor: u8| ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader(floor)), SideRows(&view), Name::new(pack));
    let low = door("test", level::UNSTAMPED);
    assert_eq!(low.sources_of(&view, &m.card_of_two), Some(SourcesOf { shown: vec![m.shown_source.clone()], not_shown: 1 }), "the shown record by its key, the deleted one counted");
    assert_eq!(low.sources_of(&view, &m.summary), Some(SourcesOf { shown: vec![m.shown_source.clone()], not_shown: 0 }), "an entity's source the same way");
    assert_eq!(door("another", level::UNSTAMPED).sources_of(&view, &m.summary), low.sources_of(&view, &m.summary), "for a row of any kind the reader is shown");
    assert_eq!(low.sources_of(&view, &m.card_of_three), None, "a card one of whose sources is above the reader's band is not shown to that reader, and answers nothing");
    let mut both = vec![m.shown_source.clone(), m.restricted_source.clone()];
    both.sort();
    assert_eq!(door("test", level::RESTRICTED).sources_of(&view, &m.card_of_three), Some(SourcesOf { shown: both, not_shown: 1 }), "to a reader of that band: two by key, the deleted one counted");
    for (nothing, why) in [(&m.bare, "a row that names no source"), (&m.far, "a row kept where the reader does not reach"), (&m.gone_source, "a deleted row"), (&RowKey::new(card_kind().table, &b"no such card"[..]), "a key where nothing stands"), (&lineage_key(&m.card_of_two), "a side row of Memory's")] {
        assert_eq!(low.sources_of(&view, nothing), None, "{why}");
    }
    assert_eq!(ScopedMemory::for_reader(ReaderScope::sealed(reader(level::RESTRICTED))).sources_of(&view, &m.card_of_two), None, "a door with no side rows answers nothing");
}

/// The promise of AFFECT-N3: a body finds the rows of ITS OWN kinds that were written from a source its reader is
/// shown. A row of another pack's kind, a row the reader is not shown and every row written from a source the
/// reader is not shown are left out, and nothing counts them.
#[test]
fn a_body_reads_the_rows_of_its_own_kinds_written_from_a_source_its_reader_is_shown_and_no_other() {
    let m = made();
    let view = m.v.view();
    let door = |pack: &'static str, floor: u8| ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader(floor)), SideRows(&view), Name::new(pack));
    let sorted = |mut keys: Vec<RowKey>| {
        keys.sort();
        keys
    };
    let low = door("test", level::UNSTAMPED);
    assert_eq!(low.rows_written_from(&view, &m.shown_source), sorted(vec![m.summary.clone(), m.card_of_two.clone()]), "the summary and the card the reader is shown; not the card above the reader's band, not the card kept elsewhere");
    assert_eq!(door("test", level::RESTRICTED).rows_written_from(&view, &m.shown_source), sorted(vec![m.summary.clone(), m.card_of_two.clone(), m.card_of_three.clone()]), "a reader of the higher band is given the third card too");
    assert_eq!(door("test", level::RESTRICTED).rows_written_from(&view, &m.restricted_source), vec![m.card_of_three.clone()]);
    assert!(low.rows_written_from(&view, &m.restricted_source).is_empty(), "a source the reader is not shown answers as one nothing was written from");
    assert!(low.rows_written_from(&view, &m.gone_source).is_empty(), "and so does a source that is gone");
    assert!(door("another", level::RESTRICTED).rows_written_from(&view, &m.shown_source).is_empty(), "no row of another pack's kind is named");
    assert!(low.rows_written_from(&view, &m.summary).is_empty(), "a row nothing was written from");
    assert!(ScopedMemory::for_reader(ReaderScope::sealed(reader(level::RESTRICTED))).rows_written_from(&view, &m.shown_source).is_empty(), "a door with no side rows answers nothing");
}
