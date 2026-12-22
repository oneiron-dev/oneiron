//! What the pack hears from `calendar`: a cancel said there, a new time (the state half of the brief's sentence 6;
//! its amounts wait for the deposit's moves).

use super::*;
use core_pack_api::rows::memory::{BeliefState, ClaimBody};
use pack_booking::forms::{BookingRef, BookingShown};
use pack_booking::kinds;

fn read(vault: &mut Vault, booking: Id) -> BookingShown {
    vault.owner(verbs::BOOKING_READ, &BookingRef { booking }, home())
}

fn offered(vault: &mut Vault, page: &Page, day: u64) -> Vec<u64> {
    starts(&slots(vault, page, day, day + DAY - 1).slots)
}

fn status_in_force(vault: &mut Vault, event: Id) -> Vec<String> {
    own_rows(vault).into_iter().filter(|(_, row)| row.kind == kinds::STATUS).filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|claim| claim.subject.0 == event && claim.belief == BeliefState::Believed).map(|claim| claim.value).collect()
}
