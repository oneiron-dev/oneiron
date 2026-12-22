//! Need CHAN-R3: a claim whose subject is a RECORD (a reaction is a claim about a turn), stated through Memory's
//! door `MemoryCalls::state_claim_about_record`: only a reader of the record states it and reads it.

use super::body_moves::{id, whole};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::*;
use core_rows::scope::{Moment, ReaderScope, Window};
use core_scope::{ScopeValue, Sight};

fn door(floor: u8) -> ScopedMemory<'static> {
    ScopedMemory::for_reader(ReaderScope::sealed(ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }))
}
fn reaction(origin: &str) -> NewClaim {
    NewClaim { subject: EntityId::of(&[b"set by the move"]), predicate: Name::new("test.reaction.mark"), value: "thumbs up".into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() }
}
