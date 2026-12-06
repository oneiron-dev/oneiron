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
    ClaimRef, EraseReport, KindSelection, PutEntityInput, PutRecordInput, SearchHit, SearchQuery, SeenRow, StateClaimInput,
    SupersedeClaimInput, TableSelection, TimeSelection,
};
use core_rows::memory::{EntityId, Source};
use core_memory::Stake;
use core_rows::store::View;
use core_base::register::Name;
use core_rows::scope::{Axis, Moment, Place, Window};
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
    let q = SearchQuery { words: Some(words.into()), vector: None, tables: vec![core_rows::memory::TABLE_RECORD], limit: 0 };
    done_as(call(gate, me, name, "memory.search", &q, place, at(5_000)))
}

fn keys(rows: &[SeenRow]) -> Vec<RowKey> {
    rows.iter().map(|r| r.key.clone()).collect()
}

/// 5.1 and 5.2: a record, an entity and a claim with their sources; read back by id, kind, place,
/// time; 5.3 by one plain search.
#[test]
fn item_5_a_record_an_entity_and_a_claim_are_kept_with_their_sources_and_read_back_five_ways() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let rec = put(&mut gate, "record", &record("the heron nests by the marsh", "heron"), home(), at(4_000));
    let entity = PutEntityInput {
        kind: core_memory::contact::KIND_CONTACT,
        origin: b"heron".to_vec(),
        label: "the heron".into(),
        fields: BTreeMap::new(),
        level: level::PRIVATE,
        written_from: vec![rec.clone()],
    };
    let ent: RowKey = done_as(call(&mut gate, me, "entity", "memory.put_entity", &entity, home(), at(4_010)));
    let subject = core_memory::entity_id(&core_memory::KIND_CONTACT, b"heron");
    assert_eq!(ent, core_memory::entity_key(subject));
    let cl: RowKey = done_as(call(&mut gate, me, "claim", "memory.state_claim", &claim(subject, "the marsh", "lives", vec![rec.clone()]), home(), at(4_020)));
    // With their sources: each derived row names the record it was written from (its lineage).
    let view = gate.store.snapshot();
    for key in [&ent, &cl] {
        let lineage = core_memory::lineage_of(&view, key).expect("a lineage row");
        assert!(lineage.written_from.contains(&rec), "{key:?} is written from the record");
    }
    // 5.2 By id.
    assert_eq!(read_row(&mut gate, "by id", &rec, home()).map(|s| s.key), Some(rec.clone()));
    // By kind.
    assert_eq!(keys(&by_kind(&mut gate, "by kind", core_memory::shapes::KIND_CLAIM, home())), vec![cl.clone()]);
    // By place.
    let at_home: Vec<SeenRow> = done_as(call(&mut gate, me, "by place", "memory.read_by_place", &TableSelection { table: core_rows::memory::TABLE_RECORD, limit: 0 }, home(), at(5_000)));
    assert_eq!(keys(&at_home), vec![rec.clone()]);
    // By time: written in [4_000, 4_005).
    let window = Window { from: Some(Moment(4_000)), until: Some(Moment(4_005)) };
    let then: Vec<SeenRow> = done_as(call(&mut gate, me, "by time", "memory.read_by_time", &TimeSelection { table: core_rows::memory::TABLE_RECORD, written: window, limit: 0 }, home(), at(5_000)));
    assert_eq!(keys(&then), vec![rec.clone()]);
    // 5.3 One plain search.
    assert_eq!(search(&mut gate, "search", "heron", home()).iter().map(|h| h.key.clone()).collect::<Vec<_>>(), vec![rec]);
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

/// 5.8 for a reader who may see less than the Owner, by place: bob, a Member of one facet of the
/// home world (start A; let in by hand as in item 2), sees the rows at his facet and none of the
/// rows at another facet, by kind, by id, or by search; asking at the other facet is refused.
#[test]
fn item_5_a_reader_whose_grant_reaches_one_facet_sees_no_row_of_another() {
    let f = Folders::new();
    let (mut gate, bob, device) = super::item_02_people_and_grants::start_a_with_bob_a_member(&f, facet("garden"));
    let garden = put(&mut gate, "garden", &record("the heron nests by the pond", "pond"), facet("garden"), at(4_000));
    let kitchen = put(&mut gate, "kitchen", &record("the key is in the kitchen drawer", "drawer"), facet("kitchen"), at(4_010));
    let seen: Vec<SeenRow> = done_as(call_from_device(&mut gate, &device, "bob by kind", "memory.read_by_kind", &KindSelection { kind: core_memory::shapes::KIND_RECORD, limit: 0 }, facet("garden"), at(5_000)));
    assert_eq!(keys(&seen), vec![garden.clone()], "bob sees his facet's row only");
    let by_id: Option<SeenRow> = done_as(call_from_device(&mut gate, &device, "bob by id", "memory.read_row", &kitchen, facet("garden"), at(5_010)));
    assert_eq!(by_id, None);
    let q = SearchQuery { words: Some("kitchen".into()), vector: None, tables: vec![core_rows::memory::TABLE_RECORD], limit: 0 };
    let hits: Vec<SearchHit> = done_as(call_from_device(&mut gate, &device, "bob searches", "memory.search", &q, facet("garden"), at(5_020)));
    assert!(hits.is_empty(), "no hit from another facet");
    let (r, receipt) = refused(call_from_device(&mut gate, &device, "bob at the kitchen", "memory.read_row", &kitchen, facet("kitchen"), at(5_030)));
    assert_eq!((r.word, receipt.map(|x| x.actor)), (core_grant::words::MISSING_POWER, Some(core_decls::grant::Holder::person(bob))));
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

/// 5.5 Change a belief by a newer claim; 5.6 archive and delete.
#[test]
fn item_5_a_belief_is_changed_by_a_newer_claim_then_rows_are_archived_and_deleted() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let rec = put(&mut gate, "record", &record("the heron moved to the lake", "lake"), home(), at(4_000));
    let entity = PutEntityInput { kind: core_memory::contact::KIND_CONTACT, origin: b"heron".to_vec(), label: "the heron".into(), fields: BTreeMap::new(), level: level::PRIVATE, written_from: Vec::new() };
    let _: RowKey = done_as(call(&mut gate, me, "entity", "memory.put_entity", &entity, home(), at(4_010)));
    let subject = core_memory::entity_id(&core_memory::KIND_CONTACT, b"heron");
    let old: RowKey = done_as(call(&mut gate, me, "claim", "memory.state_claim", &claim(subject, "the marsh", "first", Vec::new()), home(), at(4_020)));
    let old_id = core_memory::claim_id(subject, &Name::new("memory.lives_in"), b"first");
    assert_eq!(old, core_memory::claim_key(subject, old_id));
    let newer = SupersedeClaimInput { old: old_id, claim: claim(subject, "the lake", "second", vec![rec.clone()]) };
    let new: RowKey = done_as(call(&mut gate, me, "newer claim", "memory.supersede_claim", &newer, home(), at(4_030)));
    // The belief is the newer claim; the old one stays beside it, replaced.
    let body = |gate: &mut Gate, name: &str, key: &RowKey| -> core_memory::ClaimBody {
        read_row(gate, name, key, home()).expect("the claim is shown").row.read().expect("a claim's body")
    };
    let old_body = body(&mut gate, "old claim", &old);
    let new_body = body(&mut gate, "new claim", &new);
    assert_eq!(old_body.belief, core_memory::life::BeliefState::Replaced);
    assert_eq!(new_body.belief, core_memory::life::BeliefState::Believed);
    assert_eq!((new_body.supersedes, new_body.value.as_str()), (Some(old_id), "the lake"));
    // 5.6 Archive the record: no longer shown by kind; then delete the old claim: gone.
    done(call(&mut gate, me, "archive", "memory.archive", &rec, home(), at(4_100)));
    assert!(by_kind(&mut gate, "records", core_memory::shapes::KIND_RECORD, home()).is_empty(), "an archived row is not shown");
    done(call(&mut gate, me, "delete", "memory.delete", &old, home(), at(4_200)));
    assert_eq!(read_row(&mut gate, "deleted", &old, home()), None);
    assert!(gate.store.snapshot().get(&old).is_none(), "the row is gone");
    let _ = ClaimRef { subject, id: old_id };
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

/// 5.12 "Erase after the ask: the act is taken at once": after the Owner's own confirm, the tick
/// that resumes the erase lands its first commit (the door lets Memory's emptied body through
/// under the erase's mark, J3): the row is no longer shown and the erase has its case (ME-5, ME-12).
#[test]
fn item_5_an_erase_is_taken_at_once() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let rec = put(&mut gate, "record", &record("the heron nests by the marsh", "heron"), home(), at(4_000));
    erase_confirmed(&mut gate, &rec);
    assert_eq!(read_row(&mut gate, "erased", &rec, home()), None, "the erased row is no longer shown");
    let report: Option<EraseReport> = done_as(call(&mut gate, me, "report", "memory.read_erase", &rec, home(), at(4_300)));
    assert!(report.is_some(), "the erase has a case");
}

/// 5.11 "Erase after the ask", for the one Owner of a bare node.
///
/// The page (ARCH-0082 `#role-defaults-title`, Erase: Owner "own, plus veto window"; `#ai-owner`;
/// DEC-0006 `#ladder-grants`: "An Owner erases with one confirm on its own proof"; `#undo-class`:
/// "A one-way verb always goes through the owner-checked preview and confirm"): with one Owner the
/// erase is held for HIS own confirm by hand, and nothing of it is done before. Check-in's second
/// pass builds it as `AskTo::OwnProof(owner)` (TRIAL[checkin-19]); nobody else can settle it.
#[test]
fn item_5_an_erase_waits_for_an_ask() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let ann = first_person(&gate);
    let rec = put(&mut gate, "record", &record("the heron nests by the marsh", "heron"), home(), at(4_000));
    let (held_id, receipt) = held(call(&mut gate, me, "erase", "memory.erase", &rec, home(), at(4_100)));
    assert_eq!((receipt.end, receipt.actor), (crate::ReceiptEnd::Held, core_decls::grant::Holder::person(ann)));
    // The ask is his own confirm, and his only.
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &held_id).expect("the held act");
    let (ask, _) = core_checkin::read_ask(&gate.store.snapshot(), row.ask).expect("its ask");
    assert_eq!(ask.to, core_checkin::AskTo::OwnProof(ann), "held for the Owner's own confirm");
    assert_eq!(ask.proof.window_ms, None, "one Owner: no veto window");
    // Nothing of the erase before it: the row is shown, found, and the erase has no case.
    tick_quiet(&mut gate, 4_110, 8);
    assert_eq!(read_row(&mut gate, "still shown", &rec, home()).map(|r| r.key), Some(rec.clone()));
    assert_eq!(search(&mut gate, "still found", "heron", home()).len(), 1);
    let none: Option<EraseReport> = done_as(call(&mut gate, me, "no case yet", "memory.read_erase", &rec, home(), at(5_010)));
    assert!(none.is_none(), "no erase case before the confirm");
    // His confirm; one tick resumes it.
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(5_100));
    let gone: Option<SeenRow> = done_as(call(&mut gate, me, "erased", "memory.read_row", &rec, home(), at(5_200)));
    assert_eq!(gone, None, "erased after his confirm");
}

/// After an erase complete in the vault, no row of `gate.call` holds the erased words (notes-23,
/// TRIAL[gate-j7a-1]): the reads made before it (by id, by kind, a search) kept no answer, and a
/// read called again under the same call id reads again and finds nothing.
#[test]
fn item_5_after_an_erase_no_kept_answer_of_a_read_holds_the_erased_words() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let words = "the heron nests by the marsh";
    let rec = put(&mut gate, "record", &record(words, "heron"), home(), at(4_000));
    assert!(read_row(&mut gate, "by id", &rec, home()).is_some());
    assert_eq!(by_kind(&mut gate, "by kind", core_memory::shapes::KIND_RECORD, home()).len(), 1);
    assert_eq!(search(&mut gate, "search", "heron", home()).len(), 1);
    let calls = |gate: &Gate| gate.store.snapshot().scan(&crate::kinds::TABLE_CALL, b"");
    let holding = |gate: &Gate| calls(gate).iter().filter(|(_, row)| row.body.windows(words.len()).any(|w| w == words.as_bytes())).count();
    assert_eq!(holding(&gate), 0, "a read keeps no answer");
    gate.tick(at(5_050), crate::tick::TickBudget::default());
    let me = owner(&gate);
    let (held_id, _) = held(call(&mut gate, me, "erase", "memory.erase", &rec, home(), at(5_100)));
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(5_200));
    tick_quiet(&mut gate, 6_000, 8);
    let report: Option<EraseReport> = done_as(call(&mut gate, me, "report", "memory.read_erase", &rec, home(), at(7_000)));
    assert!(report.expect("a case").complete_in_vault);
    assert_eq!(holding(&gate), 0, "no gate.call row holds the erased words");
    let snap = gate.store.snapshot();
    let anywhere = snap.raw_rows().filter(|(_, row)| row.body.windows(words.len()).any(|w| w == words.as_bytes())).count();
    drop(snap);
    println!("J7-A after the erase: {} gate.call rows, {anywhere} rows of the vault hold the words", calls(&gate).len());
    // The same read, the same call id: it runs again.
    assert_eq!(read_row(&mut gate, "by id", &rec, home()), None, "a repeated read reads again");
}

/// 5.13 "reported complete only when every machine that held the bytes has confirmed", on one
/// machine: after the Owner's confirm and the tick that resumes the erase (one step, so nothing
/// else), not complete; the ticks purge, sweep the old carriers and fold this machine's
/// confirmation (J2's drains), and the report then says complete in the vault (ME-6). Two
/// machines: item 4's join and `receive`'s tests.
#[test]
fn item_5_an_erase_is_reported_complete_when_every_machine_that_held_the_bytes_confirmed() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let rec = put(&mut gate, "record", &record("the heron nests by the marsh", "heron"), home(), at(4_000));
    erase_confirmed(&mut gate, &rec);
    let before: Option<EraseReport> = done_as(call(&mut gate, me, "report before", "memory.read_erase", &rec, home(), at(4_300)));
    assert!(!before.expect("a case").complete_in_vault, "not complete before the sweep");
    for n in 0..4 {
        let r = gate.tick(at(5_000 + n * 1_000), crate::tick::TickBudget::default());
        assert!(r.refused.is_empty(), "{:?}", r.refused);
    }
    let after: Option<EraseReport> = done_as(call(&mut gate, me, "report after", "memory.read_erase", &rec, home(), at(9_000)));
    assert!(after.expect("a case").complete_in_vault, "the one machine that held the bytes swept them");
}
