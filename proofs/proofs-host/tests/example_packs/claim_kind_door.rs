//! Need CLAIM-KIND-DOOR of the fan-out, through the Gate in a rooted vault: a Claim kind a PACK declares is stated,
//! superseded and withdrawn only by that pack's own acts and its body's Memory door. The core's generic claim verbs
//! refuse it to whoever holds the core's power to write, the Owner included, as a delete of a row of a pack's table
//! is refused (`gate.row_of_a_packs_kind`); a claim of the core's own kind still goes through them.

use super::library::{FactArgs, TopicArgs, kinds, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use super::sealed_edit_then_erase::frame;
use core_gate::core_body::part_a::memory::{ARCHIVE, ClaimRef, DELETE, DELETE_OWN, RESTORE, STATE_CLAIM, SUPERSEDE_CLAIM, StateClaimInput, SupersedeClaimInput, WITHDRAW_CLAIM};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EntityId, Source, Stake, claim_key};
use core_pack_api::rows::scope::{Window, level};
use proofs_host::refused;

fn claim(kind: Name, topic: Id, value: &str) -> StateClaimInput {
    let origin = format!("a claim of {} words", value.split(' ').count() + kind.as_str().len()).into_bytes();
    StateClaimInput { kind, subject: EntityId(topic), predicate: Name::new("library.says"), value: value.into(), holds: Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin }
}

fn at<T: serde::Serialize>(args: &T) -> core_pack_api::ActInput {
    core_pack_api::ActInput { place: Some(elsewhere()), ..frame(args) }
}
