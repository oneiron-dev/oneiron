// PORTED FROM crates/oneiron/src/booking/emergency_reschedule/setting_keys.rs and emergency_reschedule/planning.rs lines 399 to 470 @ fc850abbb26
//! The proposals of an emergency plan: real slots from the solver after the affected window, at most
//! `booking.emergency.max_proposals`, and none sent below `booking.emergency.min_proposals`.
//!
//! The solve, the plan's rows, the invitation and the apology are the spine's; here are the numbers' rules, the
//! search window and the choice of proposals.

use std::collections::BTreeSet;

use crate::refusal::BookingRefusal;
use crate::solver::RankedSlot;
use crate::span::Span;

/// Today's value of `booking.emergency.max_proposals`.
pub const DEFAULT_EMERGENCY_MAX_PROPOSALS: u8 = 3;
/// Today's value of `booking.emergency.min_proposals`.
pub const DEFAULT_EMERGENCY_MIN_PROPOSALS: u8 = 2;
/// Today's value of `booking.emergency.search_span_secs`.
pub const DEFAULT_EMERGENCY_SEARCH_SPAN_SECS: u64 = 7 * 86_400;
/// The shortest search span.
pub const MIN_EMERGENCY_SEARCH_SPAN_SECS: u64 = 86_400;
/// The longest search span: the largest whole number a JSON reader keeps exact.
pub const MAX_EMERGENCY_SEARCH_SPAN_SECS: u64 = (1 << 53) - 1;

/// A count of proposals counts at least one.
///
/// # Errors
/// `InvalidConfig`.
pub fn check_proposal_count(count: u8) -> Result<u8, BookingRefusal> {
    if count >= 1 {
        Ok(count)
    } else {
        Err(BookingRefusal::InvalidConfig("an emergency plan counts at least one replacement time".to_owned()))
    }
}

/// # Errors
/// `InvalidConfig` outside one day to `2^53 - 1` seconds.
pub fn check_search_span(secs: u64) -> Result<u64, BookingRefusal> {
    if (MIN_EMERGENCY_SEARCH_SPAN_SECS..=MAX_EMERGENCY_SEARCH_SPAN_SECS).contains(&secs) {
        Ok(secs)
    } else {
        Err(BookingRefusal::InvalidConfig(format!(
            "an emergency search span is {MIN_EMERGENCY_SEARCH_SPAN_SECS} to {MAX_EMERGENCY_SEARCH_SPAN_SECS} seconds"
        )))
    }
}

/// The owner's three numbers, as read. `min_proposals` is `None` when its row does not decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmergencyProposalPolicy {
    pub max_proposals: u8,
    pub min_proposals: Option<u8>,
    pub search_span_secs: u64,
}

impl Default for EmergencyProposalPolicy {
    fn default() -> Self {
        Self {
            max_proposals: DEFAULT_EMERGENCY_MAX_PROPOSALS,
            min_proposals: Some(DEFAULT_EMERGENCY_MIN_PROPOSALS),
            search_span_secs: DEFAULT_EMERGENCY_SEARCH_SPAN_SECS,
        }
    }
}

impl EmergencyProposalPolicy {
    /// Whether a plan with `count` proposals may go out. A floor that does not decode, or one above the count,
    /// stops every plan until the owner mends it; the floor is at least one.
    ///
    /// # Errors
    /// `InvalidConfig` naming the Setting that would let the plan through.
    pub fn admit(&self, count: usize) -> Result<(), BookingRefusal> {
        let Some(floor) = self.min_proposals else {
            return Err(BookingRefusal::InvalidConfig(
                "booking.emergency.min_proposals does not decode, so no emergency plan goes out until the owner sets it"
                    .to_owned(),
            ));
        };
        if floor > self.max_proposals {
            return Err(BookingRefusal::InvalidConfig(format!(
                "emergency rescheduling is off: booking.emergency.min_proposals ({floor}) is above \
                 booking.emergency.max_proposals ({}), so no emergency plan goes out until the owner fixes the pair",
                self.max_proposals
            )));
        }
        let floor = floor.max(1);
        if count < usize::from(floor) {
            return Err(BookingRefusal::InvalidConfig(format!("this booking has fewer than {floor} live solver proposals")));
        }
        Ok(())
    }
}

/// Where replacements are sought: from the second after the affected window (inclusive end) and after now, for
/// the search span.
///
/// # Errors
/// `InvalidConstraint` when the affected window ends at the last second.
pub fn replacement_search_span(affected_end_inclusive: u64, now_utc: u64, search_span_secs: u64) -> Result<Span, BookingRefusal> {
    let start = affected_end_inclusive
        .checked_add(1)
        .ok_or_else(|| BookingRefusal::InvalidConstraint("replacement window is exhausted".to_owned()))?
        .max(now_utc.saturating_add(1));
    Ok(Span { start, end: start.saturating_add(search_span_secs) })
}

/// The proposals of one booking: the solver's slots in its order that start after now and inside the search, each
/// once, at most `max_proposals`; then the policy's floor.
///
/// # Errors
/// `InvalidConfig` from [`EmergencyProposalPolicy::admit`].
pub fn choose_proposals(
    solved: &[RankedSlot],
    search: Span,
    now_utc: u64,
    policy: &EmergencyProposalPolicy,
) -> Result<Vec<RankedSlot>, BookingRefusal> {
    let mut proposals = Vec::new();
    let mut seen = BTreeSet::new();
    for slot in solved {
        if slot.start_utc <= now_utc || slot.start_utc < search.start || slot.end_utc <= slot.start_utc {
            continue;
        }
        if seen.insert((slot.start_utc, slot.end_utc)) {
            proposals.push(slot.clone());
        }
        // Checked after a slot is taken, as the old loop did.
        if proposals.len() >= usize::from(policy.max_proposals) {
            break;
        }
    }
    policy.admit(proposals.len())?;
    Ok(proposals)
}

/// What the owner asked an emergency plan to do with each booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmergencyAction {
    /// Cancel and apologise; the visitor picks again.
    Cancel,
    /// Propose new times; the booking moves only when the visitor picks one (FIX 9635).
    RequestUpdate,
}

/// The slot an item's first calendar message names: the booking itself for a cancel, the first proposal for an
/// update. A plan with no proposal sends nothing.
#[must_use]
pub fn first_message_slot(action: EmergencyAction, booking: Span, proposals: &[RankedSlot]) -> Option<Span> {
    match action {
        EmergencyAction::Cancel => Some(booking),
        EmergencyAction::RequestUpdate => proposals.first().map(|slot| Span { start: slot.start_utc, end: slot.end_utc }),
    }
}

/// Whether an item sends a calendar message now: only a cancel of a booking that had an invitation. An update
/// sends its REQUEST at the visitor's pick, and a booking with no invitation is cancelled locally with an apology.
#[must_use]
pub const fn sends_calendar_message_now(action: EmergencyAction, had_invitation: bool) -> bool {
    matches!(action, EmergencyAction::Cancel) && had_invitation
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(start_utc: u64) -> RankedSlot {
        RankedSlot { start_utc, end_utc: start_utc + 1_800, rank: 0.5 }
    }

    #[test]
    fn the_numbers_rules_hold_their_bounds() {
        assert!(check_proposal_count(0).is_err());
        assert_eq!(check_proposal_count(1), Ok(1));
        assert!(check_search_span(MIN_EMERGENCY_SEARCH_SPAN_SECS - 1).is_err());
        assert!(check_search_span(MAX_EMERGENCY_SEARCH_SPAN_SECS + 1).is_err());
        assert_eq!(check_search_span(DEFAULT_EMERGENCY_SEARCH_SPAN_SECS), Ok(DEFAULT_EMERGENCY_SEARCH_SPAN_SECS));
    }

    #[test]
    fn a_floor_that_does_not_decode_or_passes_the_count_stops_every_plan_and_names_its_setting() {
        let unread = EmergencyProposalPolicy { min_proposals: None, ..EmergencyProposalPolicy::default() };
        assert!(unread.admit(3).unwrap_err().to_string().contains("booking.emergency.min_proposals"));
        let crossed = EmergencyProposalPolicy { min_proposals: Some(4), ..EmergencyProposalPolicy::default() };
        assert!(crossed.admit(3).unwrap_err().to_string().contains("booking.emergency.max_proposals (3)"));
        let zero_floor = EmergencyProposalPolicy { min_proposals: Some(0), ..EmergencyProposalPolicy::default() };
        assert!(zero_floor.admit(0).is_err());
        assert!(zero_floor.admit(1).is_ok());
    }

    #[test]
    fn proposals_are_real_later_distinct_slots_up_to_the_count() {
        let search = replacement_search_span(999, 500, DEFAULT_EMERGENCY_SEARCH_SPAN_SECS).unwrap();
        assert_eq!(search.start, 1_000);
        let solved = [slot(400), slot(2_000), slot(2_000), slot(4_000), slot(6_000), slot(8_000)];
        let chosen = choose_proposals(&solved, search, 500, &EmergencyProposalPolicy::default()).unwrap();
        assert_eq!(chosen.iter().map(|slot| slot.start_utc).collect::<Vec<_>>(), vec![2_000, 4_000, 6_000]);
        assert!(choose_proposals(&[slot(2_000)], search, 500, &EmergencyProposalPolicy::default()).is_err());
        assert!(replacement_search_span(u64::MAX, 0, 1).is_err());
        assert_eq!(replacement_search_span(10, 500, 60).unwrap(), Span::new(501, 561));
    }

    #[test]
    fn an_update_names_its_first_proposal_and_sends_nothing_until_the_pick() {
        let booking = Span::new(100, 200);
        assert_eq!(first_message_slot(EmergencyAction::Cancel, booking, &[]), Some(booking));
        assert_eq!(first_message_slot(EmergencyAction::RequestUpdate, booking, &[slot(2_000)]), Some(Span::new(2_000, 3_800)));
        assert!(!sends_calendar_message_now(EmergencyAction::RequestUpdate, true));
        assert!(!sends_calendar_message_now(EmergencyAction::Cancel, false));
        assert!(sends_calendar_message_now(EmergencyAction::Cancel, true));
    }
}
