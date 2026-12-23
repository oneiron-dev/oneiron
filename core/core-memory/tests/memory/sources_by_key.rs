//! The two reads of lineage from a pack's seat (the fan-out's needs AFFECT-N2 and AFFECT-N3): the SOURCES of a row
//! the reader is shown, each by its key as far as the reader is shown it and counted where not, and the rows of the
//! pack's own kinds WRITTEN FROM a source. Both are judged over what the door's reader is shown; neither names,
//! counts or hints at a row that reader is not shown.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, record, whole};
use core_memory::*;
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
    let restricted = NewRecord {
        place: whole(),
        text: "a restricted sighting".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::RESTRICTED,
        written_from: vec![],
        origin: b"act-1/2".to_vec(),
        occurred: None,
    };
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
