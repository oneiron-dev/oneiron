//! Item 5 of "What a bare node can do": "Keep a record, an entity and a claim with their sources;
//! read them back by id, kind, place and time, and by one plain search, seeing only what the reader
//! may see; change a belief by a newer claim; archive and delete. Erase after the ask: the act is
//! taken at once, and it is reported complete only when every machine that held the bytes has
//! confirmed (A22, A31)."
//!
//! Walked in the vault of start A with the core's own kinds (`memory.record`, `memory.contact`,
//! `memory.claim`): no pack is installed on a bare node.

use super::bench::*;
use crate::Gate;
use crate::core_body::part_a::memory::{
    KindSelection, PutRecordInput, SearchHit, SearchQuery, SeenRow, StateClaimInput,
};
use core_rows::memory::{EntityId, Source};
use core_memory::Stake;
use core_base::register::Name;
use core_rows::scope::{Axis, Place, Window};
use core_rows::scope::level;
use core_rows::store::RowKey;
use std::collections::BTreeMap;

pub(super) fn record(text: &str, origin: &str) -> PutRecordInput {
    PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    }
}

fn claim(subject: EntityId, value: &str, origin: &str, from: Vec<RowKey>) -> StateClaimInput {
    StateClaimInput {
        kind: core_memory::shapes::KIND_CLAIM,
        subject,
        predicate: Name::new("memory.lives_in"),
        value: value.into(),
        holds: Window { from: None, until: None },
        source: Source::Inferred,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
    }
}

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
    let q = SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: vec![core_rows::memory::TABLE_RECORD],
        limit: 0,
        inside: Vec::new(),
    };
    done_as(call(gate, me, name, "memory.search", &q, place, at(5_000)))
}

fn keys(rows: &[SeenRow]) -> Vec<RowKey> {
    rows.iter().map(|r| r.key.clone()).collect()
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

/// A facet of the home world.
fn facet(name: &str) -> Place {
    Place { facet: Axis::One(id(name)), ..home() }
}

/// 5.8 for a reader who may see less than the Owner, by band: a reader cleared below a row's
/// level does not see it.
///
/// WHAT: "seeing only what the reader may see" (Scope: a reader's `ScopeValue`, its sights, each
/// with a window and a floor of clearance).
/// WHAT HAPPENED: bob, a Member at the home world (start A, let in by hand), reads a record the
/// Owner wrote at `level::RESTRICTED` and is shown it. No notion gives a reader a clearance below
/// the highest band: a Grant and a role carry no band (`judge::scope_of`, TRIAL[gate-g3-10]: a
/// sight made from a Grant sits at `level::RESTRICTED`), and a core verb's body is not handed the
/// reader's scope value at all (`CoreFacts`, the lead's `types.rs`; part A's `reader_scope`, a
/// stand-in at the act's place up to `level::RESTRICTED`, TRIAL[verbs-a-1]).
/// WHERE: `core_grant` (no clearance on a Grant or a role); `types.rs` `CoreFacts`;
/// `core_body/part_a.rs` `reader_scope`.
/// WHOSE: GAP in Grant (and DESIGN: no page says which band a role is cleared for), then a JOIN of
/// the lead's `CoreFacts` with part A.
#[test]
#[ignore = "GAP core_grant: a Grant and a role carry no clearance band (gate-g3-10), so every reader but the Owner is cleared to level::RESTRICTED; and CoreFacts hands a core body no reader's scope (verbs-a-1)"]
fn item_5_a_reader_with_less_sight_does_not_see_a_restricted_row() {
    let f = Folders::new();
    let (mut gate, _, device) = super::item_02_people_and_grants::start_a_with_bob_a_member(&f, home());
    let mut secret = record("the key is under the stone", "stone");
    secret.level = level::RESTRICTED;
    let key = put(&mut gate, "restricted", &secret, home(), at(4_000));
    let r: Option<SeenRow> = done_as(call_from_device(&mut gate, &device, "a member reads", "memory.read_row", &key, home(), at(5_000)));
    assert_eq!(r, None, "a Member is not cleared for a restricted row");
}

/// The Owner's erase of `rec` at 4,100: held for his own confirm (an Owner's erase, Check-in's
/// `AskTo::OwnProof`), then his go by hand through `checkin.answer` at 4,200, and the one tick that
/// resumes it at 4,201. The receipt of the held act.
pub(super) fn erase_confirmed(gate: &mut Gate, rec: &RowKey) -> crate::Receipt {
    let me = owner(gate);
    tick_quiet(gate, 4_050, 8);
    let (held_id, receipt) = held(call(gate, me, "erase", "memory.erase", rec, home(), at(4_100)));
    assert_eq!(receipt.end, crate::ReceiptEnd::Held, "the erase is held with its receipt");
    let report = confirm_own(gate, me, "his own confirm", &held_id, at(4_200));
    let applied = report.receipts.iter().find(|r| r.verb == Name::new("memory.erase")).expect("the resumed erase's receipt");
    assert_eq!(applied.end, crate::ReceiptEnd::Applied);
    receipt
}
