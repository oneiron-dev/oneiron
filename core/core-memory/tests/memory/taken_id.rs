//! A body's move at an id where a row stands that the act's view does not give (needs TAKEN-ID-NOT-GIVEN and
//! P2-ENTITY-WITHHELD, one root): Memory's move answers a word of its own before anything is drafted, so the body
//! can choose another id or none, and the commit never meets a batch that expected the key absent.

use super::body_moves::{whole};
use core_base::register::{Name, Refusal};
use core_memory::words as w;
use core_memory::*;
use core_rows::scope::{Window};
use core_rows::store::{KindDecl, Shape};

fn fact_kind() -> KindDecl {
    KindDecl::new(Name::new("test.fact"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn outcome(subject: EntityId, value: &str, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.outcome"), value: value.into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() }
}
fn taken(refused: Refusal) -> Refusal {
    assert_eq!(refused.word, w::ID_TAKEN, "{}", refused.why);
    assert!(!refused.why.contains("a member's word") && !refused.why.contains("test."), "the word tells nothing of the row: {}", refused.why);
    refused
}
