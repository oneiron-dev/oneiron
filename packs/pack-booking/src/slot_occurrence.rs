// PORTED FROM crates/oneiron/src/booking/lifecycle/occurrence.rs and lifecycle/types.rs lines 60 to 90 @ fc850abbb26
//! A booked slot as the calendar event's inclusive occurrence, the window a confirm solves again over, and the
//! reason a cap override carries.

use crate::refusal::BookingRefusal;
use crate::solver::RankedSlot;
use crate::span::Span;

/// Today's value of `booking.confirm.alternatives_pad_secs`: how far around a taken slot other slots are sought.
pub const DEFAULT_CONFIRM_ALTERNATIVES_PAD_SECS: u64 = 24 * 60 * 60;
/// Today's value of `booking.cap_override.reason_max_bytes`.
pub const DEFAULT_CAP_OVERRIDE_REASON_MAX_BYTES: usize = 4_096;

fn slot_refused() -> BookingRefusal {
    BookingRefusal::InvalidConstraint("booking slot must satisfy start < end".to_owned())
}

/// A half-open slot as the inclusive occurrence of its event.
///
/// # Errors
/// `InvalidConstraint` for an empty slot.
pub fn inclusive_occurrence(slot: Span) -> Result<(u64, u64), BookingRefusal> {
    let end = slot.end.checked_sub(1).filter(|end| *end >= slot.start).ok_or_else(slot_refused)?;
    Ok((slot.start, end))
}

/// An event's inclusive occurrence as a half-open slot.
#[must_use]
pub const fn half_open_occurrence(start: u64, end_inclusive: u64) -> Span {
    Span { start, end: end_inclusive.saturating_add(1) }
}

/// The inclusive window a confirm solves again over: the held slot padded by `pad_secs` either side, so a taken
/// slot answers with other slots near it.
///
/// # Errors
/// `InvalidConstraint` for an empty slot.
pub fn confirm_solve_window(slot: Span, pad_secs: u64) -> Result<(u64, u64), BookingRefusal> {
    let (start, end) = inclusive_occurrence(slot)?;
    Ok((start.saturating_sub(pad_secs), end.saturating_add(pad_secs)))
}

/// Whether a solve still offers exactly this slot: nothing confirms on a slot the solver no longer offers.
#[must_use]
pub fn offers_slot(slots: &[RankedSlot], slot: Span) -> bool {
    slots.iter().any(|ranked| ranked.start_utc == slot.start && ranked.end_utc == slot.end)
}

/// A slot of a hold or a move must not be empty.
///
/// # Errors
/// `InvalidConstraint` for an empty slot.
pub fn validate_slot(slot: Span) -> Result<(), BookingRefusal> {
    if slot.start >= slot.end {
        return Err(slot_refused());
    }
    Ok(())
}

/// The owner's reason for booking past a meeting cap: not blank, at most `max_bytes` (the Setting
/// `booking.cap_override.reason_max_bytes`).
///
/// # Errors
/// `InvalidConstraint` naming the bound.
pub fn validate_cap_override_reason(reason: &str, max_bytes: usize) -> Result<(), BookingRefusal> {
    if reason.trim().is_empty() || reason.len() > max_bytes {
        return Err(BookingRefusal::InvalidConstraint(format!(
            "a cap override reason must be 1 to {max_bytes} bytes and not blank"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_occurrence_is_the_slot_with_its_last_second_and_back() {
        assert_eq!(inclusive_occurrence(Span::new(100, 160)), Ok((100, 159)));
        assert!(inclusive_occurrence(Span::new(100, 100)).is_err());
        assert_eq!(half_open_occurrence(100, 159), Span::new(100, 160));
        assert_eq!(confirm_solve_window(Span::new(100_000, 101_800), DEFAULT_CONFIRM_ALTERNATIVES_PAD_SECS), Ok((13_600, 188_199)));
    }

    #[test]
    fn a_confirm_needs_the_exact_slot_offered() {
        let offered = [RankedSlot { start_utc: 0, end_utc: 60, rank: 0.5 }];
        assert!(offers_slot(&offered, Span::new(0, 60)));
        assert!(!offers_slot(&offered, Span::new(0, 61)));
        assert!(validate_slot(Span::new(5, 5)).is_err());
    }

    #[test]
    fn a_cap_override_reason_is_not_blank_and_within_its_setting() {
        assert!(validate_cap_override_reason("  ", 4_096).is_err());
        assert!(validate_cap_override_reason("a friend of the host", 4_096).is_ok());
        assert!(validate_cap_override_reason("12345", 4).is_err());
    }
}
