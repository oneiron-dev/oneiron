use super::bench::*;
use crate::Gate;
use crate::core_body::part_a::memory::{
    KindSelection, PutRecordInput, SearchHit, SeenRow,
};
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::scope::level;
use core_rows::store::RowKey;
use crate::laboratory::stated_record as record;

pub(super) fn put(gate: &mut Gate, name: &str, input: &PutRecordInput, place: Place, t: crate::Times) -> RowKey {
    let me = owner(gate);
    done_as(call(gate, me, name, "memory.put_record", input, place, t))
}

fn read_row(gate: &mut Gate, name: &str, key: &RowKey, place: Place) -> Option<SeenRow> {
    let me = owner(gate);
    done_as(call(gate, me, name, "memory.read_row", key, place, at(5_000)))
}

fn by_kind(gate: &mut Gate, name: &str, kind: Name, place: Place) -> Vec<SeenRow> {
    let me = owner(gate);
    done_as(call(gate, me, name, "memory.read_by_kind", &KindSelection { kind, limit: 0 }, place, at(5_000)))
}

fn search(gate: &mut Gate, name: &str, words: &str, place: Place) -> Vec<SearchHit> {
    let me = owner(gate);
    let q = crate::laboratory::word_query(core_rows::memory::TABLE_RECORD, words);
    done_as(call(gate, me, name, "memory.search", &q, place, at(5_000)))
}

/// 5.4 Seeing only what the reader may see, for the one reader a bare node can prove: a row at
/// another world is not shown to a read made at this world, by id, by kind or by search.
#[test]
fn item_5_a_read_at_one_place_does_not_show_a_row_of_another_place() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let away = Place::whole_world(id("away world"));
    let there = put(&mut gate, "away", &record("the otter slides at the weir", "otter"), away, at(4_000));
    put(&mut gate, "here", &record("the heron nests by the marsh", "heron"), home(), at(4_010));
    assert_eq!(read_row(&mut gate, "by id from home", &there, home()), None);
    assert!(by_kind(&mut gate, "by kind from home", core_memory::shapes::KIND_RECORD, home()).iter().all(|r| r.key != there));
    assert!(search(&mut gate, "search from home", "otter", home()).is_empty());
    assert_eq!(read_row(&mut gate, "by id there", &there, away).map(|r| r.key), Some(there));
}

#[test]
#[ignore = "GAP core_grant: a Grant and a role carry no clearance band (gate-g3-10), so every reader but the Owner is cleared to level::RESTRICTED; and CoreFacts hands a core body no reader's scope (verbs-a-1)"]
fn item_5_a_reader_with_less_sight_does_not_see_a_restricted_row() {
    let f = Folders::new();
    let (mut gate, device) = super::item_02_people_and_grants::start_a_with_bob_a_member(&f, home());
    let mut secret = record("the key is under the stone", "stone");
    secret.level = level::RESTRICTED;
    let key = put(&mut gate, "restricted", &secret, home(), at(4_000));
    let r: Option<SeenRow> = done_as(crate::laboratory::call_on_at(&mut gate, &device, Name::new("memory.read_row"), &key, home(), 5_000));
    assert_eq!(r, None, "a Member is not cleared for a restricted row");
}
