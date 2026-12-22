//! The rules of the old moves (`booking/lifecycle/transition.rs`), each through the base host, and the close and
//! reopen every pack owes.

use super::*;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, TABLE_ENTITY};
use pack_booking::forms::{BookingRef, BookingShown, MoveAsk};
use pack_booking::{kinds};
use pack_calendar::forms::{EventRef, EventSeen};

fn events(vault: &mut Vault) -> Vec<Id> {
    scan(vault).into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).filter_map(|(key, _)| Id::from_stored(&key.key)).collect()
}

fn event_seen(vault: &mut Vault, event: Id) -> EventSeen {
    vault.owner(pack_calendar::verbs::READ, &EventRef { event }, home())
}

fn read(vault: &mut Vault, booking: Id) -> BookingShown {
    vault.owner(verbs::BOOKING_READ, &BookingRef { booking }, home())
}

fn move_ask(booking: Id, token: Option<&str>, start_utc: u64) -> MoveAsk {
    MoveAsk { booking, token: token.map(str::to_owned), start_utc, end_utc: start_utc + HOUR, visitor_zone: "UTC".to_owned(), start_wall: wall(start_utc), end_wall: wall(start_utc + HOUR) }
}

/// The believed status claims of the pack about one event.
fn status_in_force(vault: &mut Vault, event: Id) -> Vec<String> {
    own_rows(vault)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::STATUS)
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|claim| claim.subject.0 == event && claim.belief == BeliefState::Believed)
        .map(|claim| claim.value)
        .collect()
}
