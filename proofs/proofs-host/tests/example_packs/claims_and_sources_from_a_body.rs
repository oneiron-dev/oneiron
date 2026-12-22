//! A pack's body ACCEPTS and WITHDRAWS a Claim of its own kind, and is told how the sources of its own row stand to
//! its caller (`MemoryCalls::accept_claim`, `withdraw_claim`, `sources_seen`), through the Gate in a rooted vault.
//! Each is judged over the view of the act: a caller who is not shown the claim moves nothing and learns nothing.

use super::library::{FactArgs, TopicArgs, verbs};
use super::memory_from_a_body::{elsewhere, page, vault};
use super::sealed_edit_then_erase::frame;
use super::home;
use core_gate::core_body::part_a::memory::{DELETE, STATE_CLAIM, StateClaimInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, ClaimId, EntityId, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, claim_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::RowKey;
use proofs_host::{Vault, refused};

/// The claim as the Store holds it.
fn stored(vault: &mut Vault, key: &RowKey) -> ClaimBody {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(at, _)| at == key).and_then(|(_, row)| row.read::<ClaimBody>()).expect("the claim is stored and reads")
}

fn frame_at<T: serde::Serialize>(args: &T) -> core_pack_api::ActInput {
    core_pack_api::ActInput { place: Some(elsewhere()), ..frame(args) }
}

fn page_at_elsewhere(vault: &mut Vault) -> Id {
    vault.owner(verbs::ADD_PAGE, &super::library::PageArgs { text: "a page elsewhere".into() }, elsewhere())
}
