//! Need CHAN-R3: a claim whose subject is a RECORD (a reaction is a claim about a turn), stated through Memory's
//! door `MemoryCalls::state_claim_about_record`: only a reader of the record states it and reads it.

use super::body_moves::{Vault, human, id, record_kind, whole};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, TABLE_CLAIM, record_subject};
use core_rows::scope::{Moment, ReaderScope, Window, level};
use core_rows::store::{KindDecl, Shape};
use core_scope::{ScopeValue, Sight};
use std::collections::BTreeMap;

fn reaction_kind() -> KindDecl {
    KindDecl::new(Name::new("test.reaction"), TABLE_CLAIM, Shape::Claim)
}
fn door(floor: u8) -> ScopedMemory<'static> {
    ScopedMemory::for_reader(ReaderScope::sealed(ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }))
}
fn reaction(origin: &str) -> NewClaim {
    NewClaim { subject: EntityId::of(&[b"set by the move"]), predicate: Name::new("test.reaction.mark"), value: "thumbs up".into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() }
}

/// The promise: a reader of a restricted turn states a reaction about it, under the record's subject, and reads it
/// back; the door: a reader below the turn's band is answered `memory.not_shown` for the statement, and is not
/// given the reaction, though the reaction's own band is the lowest.
#[test]
fn a_claim_about_a_record_is_stated_and_read_only_by_a_reader_of_the_record() {
    let mut v = Vault::new();
    let turn = NewRecord { place: whole(), text: "the turn".into(), fields: BTreeMap::new(), source: Source::UserStated, level: level::RESTRICTED, written_from: vec![], origin: b"act-1/turn".to_vec() };
    let (rid, batch) = put_record(&v.view(), &record_kind(), &human(10), turn).expect("the turn");
    v.apply(&human(10), batch);
    let turn = record_key(rid);

    let low = door(level::SENSITIVE);
    assert_eq!(low.state_claim_about_record(&v.view(), &reaction_kind(), &human(20), &turn, reaction("act-2/r")).unwrap_err().word, w::NOT_SHOWN, "a reader below the turn");
    let (cid, batch) = door(level::RESTRICTED).state_claim_about_record(&v.view(), &reaction_kind(), &human(20), &turn, reaction("act-2/r")).expect("a reader of the turn states it");
    v.apply(&human(20), batch);
    let key = claim_key(record_subject(rid), cid);
    assert!(door(level::RESTRICTED).read_row(&v.view(), &key).is_some(), "the reader of the turn reads the reaction");
    assert_eq!(low.read_row(&v.view(), &key), None, "a reader below the turn is not given the reaction");
    let (_, batch) = erase_taken(&v.view(), &human(30), &turn).expect("the turn is erased");
    v.apply(&human(30), batch);
    assert_eq!(door(level::RESTRICTED).read_row(&v.view(), &key), None, "an erase of the turn takes the reaction");
}
